//! Автоотметка сбора: какие строки уведомлений — награды, и дешёвый детектор появления новых строк.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::frame::Frame;

static REWARD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)кристалл\w*\s+реактор|унци[яйи]\w*|закладк\w*|наук\w*\s+обо\s+вс[её]м|",
        r"reactor\s*crystal|[o0]unces?|bookmark|science\s+of\s+all\s+things|",
        r"(?:посылк\w*|package|parcel)\s*[xх×]?\s*[1ilі|]\b|",
        r"(?<![\dA-Za-z])[xх×]\s?\d{1,6}\b|(?<=[a-zа-я])[xх×]\d{1,6}\b"
    ))
    .unwrap()
});
static NOT_REWARD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(не|сдать|передать|нужно|требуется|осталось|принесите|найдите|отнесите|not|submit|find|required|deliver)\b",
        r"|\d+\s*/\s*\d+"
    ))
    .unwrap()
});
// «Потерянная посылка»: в уведомлении название бегущей строкой и обрезано («отерянная по x1»),
// а распознаватель читает кириллицу латинскими двойниками («OTePa OX1», «П» как «l»: «lorepa X1», середина слова: «rePAHHa nOCI X1», «HHanOCbIAKa x1») — ловим и начало слова
static PACKAGE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)посыл|package|parcel|(?:^|[^a-zа-я])[пnl1|i]?[оo][тtr][еe][рp]|[рp][яa][нh][нh][аaя]|[пn][оo][сc](?:[ыb]|[il1|](?:\s|$))").unwrap());

/// Строки, похожие на полученную награду (строки заданий отбрасываются).
pub fn reward_lines(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|ln| {
            let t = ln.trim().replace('ё', "е");
            if t.chars().count() < 2 || NOT_REWARD_RE.is_match(&t).unwrap_or(false) {
                return None;
            }
            REWARD_RE.is_match(&t).unwrap_or(false).then(|| ln.trim().to_string())
        })
        .collect()
}

/// Какой тип точки мог дать награду: пока уверенно различается только посылка; None — любой.
pub fn reward_groups(lines: &[String]) -> Option<Vec<&'static str>> {
    lines.iter().any(|l| PACKAGE_RE.is_match(l).unwrap_or(false)).then(|| vec!["mail"])
}

/// Дешёвая проверка «появилось ли новое уведомление» без OCR (как ChangeGate в Python-версии):
/// кадр уменьшается в 4 раза, ищутся новые яркие пиксели; возвращается рамка нового текста.
pub struct ChangeGate {
    pub scale: usize,
    pub min_pixels: usize,
    pub bright: f32,
    pub motion_frac: f32,
    /// последний кадр отброшен из-за движения сцены (полёт, поворот камеры): уведомление могло
    /// появиться, но детектор его не отличит — worker тогда читает колонку по таймеру
    pub moving: bool,
    prev: Vec<Option<(usize, usize, Vec<f32>)>>,
}

impl Default for ChangeGate {
    fn default() -> Self {
        ChangeGate { scale: 4, min_pixels: 18, bright: 150.0, motion_frac: 0.06, moving: false, prev: Vec::new() }
    }
}

impl ChangeGate {
    pub fn reset(&mut self) {
        self.moving = false;
        self.prev.clear();
    }

    pub fn check(&mut self, idx: usize, rgb: &Frame) -> Option<(usize, usize, usize, usize)> {
        let narrow_over = 700;
        self.moving = false;
        while self.prev.len() <= idx {
            self.prev.push(None);
        }
        let k = self.scale;
        let small = rgb.luma_decimated(k);
        let prev = self.prev[idx].replace(small.clone())?;
        let (w, h, cur) = small;
        if (prev.0, prev.1) != (w, h) {
            return None;
        }
        let prev = prev.2;
        let (mut n, mut ymin, mut ymax, mut xmin, mut xmax) = (0, usize::MAX, 0, usize::MAX, 0);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if cur[i] > self.bright && cur[i] - prev[i] > 40.0 {
                    n += 1;
                    ymin = ymin.min(y);
                    ymax = ymax.max(y);
                    xmin = xmin.min(x);
                    xmax = xmax.max(x);
                }
            }
        }
        if n < self.min_pixels {
            return None;
        }
        // камера поворачивается / сцена движется: заметно меняется и то, что вне строк с новым текстом
        if (ymax - ymin) as f32 > 0.55 * h as f32 {
            self.moving = true;
            return None;
        }
        let (lo, hi) = (ymin.saturating_sub(2), (ymax + 3).min(h));
        let outside = (0..h).filter(|y| *y < lo || *y >= hi);
        let (mut changed, mut total) = (0usize, 0usize);
        for y in outside {
            for x in 0..w {
                let i = y * w + x;
                total += 1;
                if (cur[i] - prev[i]).abs() > 40.0 {
                    changed += 1;
                }
            }
        }
        if total > 0 && changed as f32 / total as f32 > self.motion_frac {
            self.moving = true;
            return None;
        }
        let pad = 6;
        let y0 = ymin.saturating_sub(pad) * k;
        let y1 = ((ymax + pad) * k).min(rgb.h);
        let (mut x0, mut x1) = (0, rgb.w);
        if rgb.w > narrow_over {
            x0 = xmin.saturating_sub(40) * k;
            x1 = ((xmax + 40) * k).min(rgb.w);
            if x1 - x0 < 360 {
                let mid = (x0 + x1) / 2;
                x0 = mid.saturating_sub(180);
                x1 = (mid + 180).min(rgb.w);
            }
        }
        Some((x0, y0, x1, y1))
    }
}
