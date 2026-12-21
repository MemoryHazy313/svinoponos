//! Распознавание текста: модели PP-OCRv4 (те же, что у rapidocr в Python-версии) через ONNX Runtime.
//!
//! Отличия от Python-версии, найденные профилированием:
//! * UID — одна строка, поэтому детектор текста не запускается: только распознавание (≈1,3 с → ≈20 мс);
//! * уведомления о наградах: детектор без растягивания (раньше полоса раздувалась до 736 по меньшей стороне),
//!   без дополнения до квадрата и без классификатора поворота (≈320 → ≈150 мс).
//!
//! Библиотека onnxruntime подгружается динамически: onnxruntime.dll рядом с exe или путь в SVINOPONOS_ORT.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

use fancy_regex::Regex;
use ndarray::Array4;
use ort::session::Session;
use ort::value::TensorRef;

use crate::frame::Frame;

pub const DET_MODEL: &str = "ch_PP-OCRv4_det_infer.onnx";
pub const REC_MODEL: &str = "ch_PP-OCRv4_rec_infer.onnx";
const REC_H: usize = 48;
const REC_MIN_W: usize = 320;
const TEXT_SCORE: f32 = 0.5;

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn ort_library() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SVINOPONOS_ORT") {
        return Some(PathBuf::from(p));
    }
    let name = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" };
    let exe_dir = crate::paths::program_dir();
    [exe_dir.join(name), exe_dir.join("ort").join(name)].into_iter().find(|p| p.is_file())
}

fn environment() -> Result<&'static ort::environment::Environment, String> {
    ENV.get_or_init(|| {
        let lib = ort_library().ok_or(crate::t!("не найдена библиотека onnxruntime (onnxruntime.dll рядом с программой)", "onnxruntime library not found (onnxruntime.dll next to the program)"))?;
        ort::init_from(&lib)
            .map_err(|e| format!("onnxruntime {}: {e}", lib.display()))?
            .with_name("svinoponos")
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// Папка с моделями: models рядом с exe, затем rust/models при запуске из исходников, затем SVINOPONOS_MODELS.
pub fn models_dir() -> Option<PathBuf> {
    let mut c = vec![crate::paths::program_dir().join("models")];
    if let Some(p) = std::env::var_os("SVINOPONOS_MODELS") {
        c.insert(0, PathBuf::from(p));
    }
    // запуск из исходников: target/release/<exe> или target/release/deps/<тест> → rust/models
    // (без вшитого пути к папке проекта — в exe не должно оставаться имени пользователя)
    let prog = crate::paths::program_dir();
    c.push(prog.join("..").join("..").join("models"));
    c.push(prog.join("..").join("..").join("..").join("models"));
    c.into_iter().find(|d| d.join(REC_MODEL).is_file())
}

/// Рамка строки в координатах кадра.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBox {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub score: f32,
}

pub struct Ocr {
    det: Mutex<Session>,
    rec: Mutex<Session>,
    chars: Vec<String>,
}

fn session(path: &Path, threads: usize) -> Result<Session, String> {
    let env = environment()?;
    let e = |e: ort::Error| e.to_string();
    Session::builder(env)
        .map_err(e)?
        .with_intra_threads(threads.max(1))
        .map_err(|x| x.to_string())?
        .with_inter_threads(1)
        .map_err(|x| x.to_string())?
        // без холостого ожидания потоков: иначе ONNX Runtime греет ядра вхолостую и отнимает кадры у игры
        .with_intra_op_spinning(false)
        .map_err(|x| x.to_string())?
        .with_inter_op_spinning(false)
        .map_err(|x| x.to_string())?
        .commit_from_file(path)
        .map_err(|x| format!("{}: {x}", path.display()))
}

impl Ocr {
    pub fn new(threads: usize) -> Result<Ocr, String> {
        let dir = models_dir().ok_or(crate::t!("не найдены модели распознавания (папка models рядом с программой)", "recognition models not found (the models folder next to the program)"))?;
        let det = session(&dir.join(DET_MODEL), threads)?;
        let rec = session(&dir.join(REC_MODEL), threads)?;
        let character = rec
            .metadata()
            .map_err(|e| e.to_string())?
            .custom("character")
            .ok_or("в модели распознавания нет словаря")?;
        // как CTCLabelDecode: blank + словарь + пробел
        let mut chars = vec![String::new()];
        chars.extend(character.lines().map(str::to_string));
        chars.push(" ".into());
        Ok(Ocr { det: Mutex::new(det), rec: Mutex::new(rec), chars })
    }

    // ------------------------------------------------------------------ распознавание строки

    /// Одна строка текста (кадр RGB). Возвращает текст и уверенность.
    pub fn recognize(&self, img: &Frame) -> Result<(String, f32), String> {
        if img.w == 0 || img.h == 0 {
            return Ok((String::new(), 0.0));
        }
        let ratio = img.w as f32 / img.h as f32;
        let width = REC_MIN_W.max((REC_H as f32 * ratio) as usize);
        let rw = ((REC_H as f32 * ratio).ceil() as usize).clamp(1, width);
        let r = img.resize(rw, REC_H);
        let mut x = Array4::<f32>::zeros((1, 3, REC_H, width));
        for yy in 0..REC_H {
            for xx in 0..rw {
                let p = r.px(xx, yy);
                // модель обучена на BGR (порядок OpenCV)
                for (c, v) in [p[2], p[1], p[0]].into_iter().enumerate() {
                    x[[0, c, yy, xx]] = v as f32 / 255.0 * 2.0 - 1.0;
                }
            }
        }
        let mut rec = self.rec.lock().unwrap();
        let out = rec
            .run(ort::inputs![TensorRef::from_array_view(&x).map_err(|e| e.to_string())?])
            .map_err(|e| e.to_string())?;
        let probs = out[0].try_extract_array::<f32>().map_err(|e| e.to_string())?;
        let shape = probs.shape().to_vec(); // [1, T, классов]
        let (steps, classes) = (shape[1], shape[2]);
        let flat = probs.as_slice().ok_or("выход модели не непрерывен")?;
        let mut text = String::new();
        let mut confs = Vec::new();
        let mut last = usize::MAX;
        for t in 0..steps {
            let row = &flat[t * classes..(t + 1) * classes];
            let (idx, p) = row.iter().enumerate().fold((0, f32::MIN), |b, (i, &v)| if v > b.1 { (i, v) } else { b });
            if idx != 0 && idx != last {
                if let Some(ch) = self.chars.get(idx) {
                    text.push_str(ch);
                    confs.push(p);
                }
            }
            last = idx;
        }
        let score = if confs.is_empty() { 0.0 } else { confs.iter().sum::<f32>() / confs.len() as f32 };
        Ok((text, score))
    }

    // ------------------------------------------------------------------ поиск строк

    /// Поиск строк детектором DB. limit — наибольшая сторона, до которой уменьшается кадр
    /// (кадр меньше этого не растягивается).
    pub fn detect(&self, img: &Frame, limit: usize) -> Result<Vec<TextBox>, String> {
        let s = if img.w.max(img.h) > limit { limit as f32 / img.w.max(img.h) as f32 } else { 1.0 };
        let r32 = |v: usize| (((v as f32 * s) / 32.0).round() as usize * 32).max(32);
        let (dw, dh) = (r32(img.w), r32(img.h));
        let r = img.resize(dw, dh);
        let mut x = Array4::<f32>::zeros((1, 3, dh, dw));
        for yy in 0..dh {
            for xx in 0..dw {
                let p = r.px(xx, yy);
                for (c, v) in [p[2], p[1], p[0]].into_iter().enumerate() {
                    x[[0, c, yy, xx]] = v as f32 / 255.0 * 2.0 - 1.0;
                }
            }
        }
        let prob: Vec<f32> = {
            let mut det = self.det.lock().unwrap();
            let out = det
                .run(ort::inputs![TensorRef::from_array_view(&x).map_err(|e| e.to_string())?])
                .map_err(|e| e.to_string())?;
            let a = out[0].try_extract_array::<f32>().map_err(|e| e.to_string())?;
            a.iter().copied().collect()
        };
        Ok(boxes_from_prob(&prob, dw, dh, img.w, img.h))
    }

    /// Все строки кадра сверху вниз (детектор + распознавание), с отсевом неуверенных.
    pub fn read_lines(&self, img: &Frame, limit: usize) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for b in self.detect(img, limit)? {
            let (t, sc) = self.recognize(&img.crop(b.x0, b.y0, b.x1, b.y1))?;
            if sc >= TEXT_SCORE && !t.is_empty() {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// UID: увеличение мелкого текста как в Python-версии и только распознавание строки.
    pub fn read_uid(&self, img: &Frame) -> Result<Option<String>, String> {
        let up = if img.h < 64 { img.upscale_nearest((64 / img.h.max(1) + 1).max(2)) } else { img.clone() };
        let (t, _) = self.recognize(&up)?;
        Ok(parse_uid(&t))
    }

    /// Полоса уведомления о награде: чёрные поля вокруг, детектор без растягивания.
    pub fn read_reward_strip(&self, strip: &Frame) -> Result<Vec<String>, String> {
        let padded = strip.pad(16, 16, 16, 16, [0, 0, 0]);
        self.read_lines(&padded, 960)
    }
}

/// Постобработка DB: порог 0,3, расширение 2×2, связные области, средняя уверенность ≥ 0,5,
/// расширение рамки (unclip 1,6) и перевод в координаты исходного кадра. Текст в игре горизонтальный,
/// поэтому рамки прямоугольные, без поворота.
pub fn boxes_from_prob(prob: &[f32], w: usize, h: usize, src_w: usize, src_h: usize) -> Vec<TextBox> {
    let mut bin = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            // cv2.dilate с ядром 2×2 (якорь в центре → соседи слева и сверху)
            let on = |xx: usize, yy: usize| prob[yy * w + xx] > 0.3;
            bin[y * w + x] = on(x, y) || (x > 0 && on(x - 1, y)) || (y > 0 && on(x, y - 1)) || (x > 0 && y > 0 && on(x - 1, y - 1));
        }
    }
    let mut seen = vec![false; w * h];
    let mut boxes = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !bin[start] || seen[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if bin[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let (bw, bh) = ((x1 - x0) as f32, (y1 - y0) as f32);
        if bw.min(bh) < 3.0 {
            continue;
        }
        let mut sum = 0.0;
        for y in y0..=y1 {
            for x in x0..=x1 {
                sum += prob[y * w + x];
            }
        }
        let score = sum / ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
        if score < 0.5 {
            continue;
        }
        let d = bw * bh * 1.6 / (2.0 * (bw + bh));
        let (ex0, ey0, ex1, ey1) = (x0 as f32 - d, y0 as f32 - d, x1 as f32 + d, y1 as f32 + d);
        if (ex1 - ex0).min(ey1 - ey0) < 5.0 {
            continue;
        }
        let sx = |v: f32| ((v / w as f32 * src_w as f32).round()).clamp(0.0, src_w as f32) as usize;
        let sy = |v: f32| ((v / h as f32 * src_h as f32).round()).clamp(0.0, src_h as f32) as usize;
        let b = TextBox { x0: sx(ex0), y0: sy(ey0), x1: sx(ex1), y1: sy(ey1), score };
        if b.x1 - b.x0 > 3 && b.y1 - b.y0 > 3 {
            boxes.push(b);
        }
    }
    // сверху вниз, в одной строке (разница по высоте < 10) — слева направо
    boxes.sort_by_key(|b| (b.y0, b.x0));
    for i in 0..boxes.len().saturating_sub(1) {
        for j in (0..=i).rev() {
            if boxes[j + 1].y0.abs_diff(boxes[j].y0) < 10 && boxes[j + 1].x0 < boxes[j].x0 {
                boxes.swap(j, j + 1);
            } else {
                break;
            }
        }
    }
    boxes
}

// ---------------------------------------------------------------------- разбор UID

static UID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?<![0-9])([0-9]{10})(?![0-9])").unwrap());
static UID_LABEL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)u\W?[il1|]\W?d").unwrap());
static DIGIT_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?<=[0-9])[ \u00a0](?=[0-9])").unwrap());

fn fix_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'O' | 'o' | 'О' | 'о' | 'D' => '0',
            'I' | 'l' | '|' | 'і' => '1',
            'S' => '5',
            'B' => '8',
            'З' => '3',
            'Б' => '6',
            'g' | 'q' => '9',
            c => c,
        })
        .collect()
}

/// Сначала после метки «UID», затем где угодно; пробел внутри числа — только если иначе не находится.
pub fn parse_uid(text: &str) -> Option<String> {
    let mut chunks = Vec::new();
    if let Some(m) = UID_LABEL.find(text) {
        chunks.push(&text[m.end()..]);
    }
    chunks.push(text);
    for chunk in chunks {
        let cleaned = fix_digits(chunk);
        if let Ok(Some(c)) = UID_RE.captures(&cleaned) {
            return c.get(1).map(|m| m.as_str().to_string());
        }
        let joined = DIGIT_SPACE.replace_all(&cleaned, "").to_string();
        if let Ok(Some(c)) = UID_RE.captures(&joined) {
            return c.get(1).map(|m| m.as_str().to_string());
        }
    }
    None
}
