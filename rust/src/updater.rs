//! Обновление программы с GitHub Releases — единственное место, где программа ходит в сеть, и только
//! если пользователь это разрешил (config.json → "updates"."check") или сам нажал «Проверить обновления».
//!
//! Обращения: GET api.github.com/repos/gtkdmg/svinoponos/releases/latest (описание последнего релиза),
//! затем, по кнопке «Обновить», — архив релиза и файл его SHA-256 с github.com (GitHub отдаёт файлы
//! через свои серверы *.githubusercontent.com). Заголовок User-Agent — только «SvinoPonos/<версия>».
//!
//! Порядок обновления:
//! 1. скачать `<архив>.sha256` и сам архив в папку `update/` рядом с exe, сверить SHA-256;
//! 2. распаковать в `update/unpacked`, отбросив пути с `..`, абсолютные и с буквой диска;
//! 3. каждый файл из архива: старый переименовать в `<имя>.old`, новый скопировать на его место.
//!    Папки `data/` и `profiles/` не трогаются никогда; в `models/` меняются только файлы, пришедшие
//!    в архиве. Ошибка посередине — всё возвращается как было;
//! 4. запустить новый exe и закрыть текущий. Новый при старте удаляет `*.old` по списку и папку `update/`.
//!
//! Разбор ответа, сравнение версий, проверка суммы, распаковка и замена — чистые функции с тестами
//! (tests/updater.rs); сеть только в `fetch_latest` и `download`.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{t, tf};

pub const REPO: &str = "gtkdmg/svinoponos";
pub const LATEST_URL: &str = "https://api.github.com/repos/gtkdmg/svinoponos/releases/latest";
/// Скачиваем только файлы релизов этого репозитория.
pub const DOWNLOAD_PREFIX: &str = "https://github.com/gtkdmg/svinoponos/releases/download/";
/// Имя exe внутри архива релиза (релиз собирается под Windows).
pub const EXE_NAME: &str = "svinoponos.exe";
/// Папка для скачанного и распакованного рядом с exe.
pub const UPDATE_DIR: &str = "update";
/// Список переименованных файлов `*.old`: новая версия удаляет их при старте.
const OLD_LIST: &str = "old_files.txt";
/// Папки пользователя, которые обновление не трогает ни при каких условиях.
const PROTECTED: [&str; 3] = ["data", "profiles", UPDATE_DIR];
/// Как часто проверять в фоне при запуске.
pub const CHECK_EVERY_SECS: i64 = 24 * 3600;
/// Сколько символов описания релиза показывать.
pub const BODY_LIMIT: usize = 1500;

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// ------------------------------------------------------------ версии

/// Семантическая версия: числа и необязательная пометка после `-` (2.1.0-beta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub nums: Vec<u64>,
    pub pre: Option<String>,
}

impl Version {
    /// "v2.0.3", "2.0.3", "V2.1", "2.1.0-beta.1", "2.0.3+build" → версия; мусор → None.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next().unwrap_or(s);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            Some(_) => return None,
            None => (s, None),
        };
        let nums: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
        let nums = nums?;
        if nums.is_empty() || nums.len() > 4 {
            return None;
        }
        Some(Version { nums, pre })
    }

    fn num(&self, i: usize) -> u64 {
        self.nums.get(i).copied().unwrap_or(0)
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        let n = self.nums.len().max(o.nums.len());
        for i in 0..n {
            match self.num(i).cmp(&o.num(i)) {
                std::cmp::Ordering::Equal => {}
                other => return other,
            }
        }
        // 2.1.0-beta < 2.1.0
        match (&self.pre, &o.pre) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// Версия `remote` новее `current`? Неразборчивые версии — не новее (обновлять на непонятное не будем).
pub fn is_newer(remote: &str, current: &str) -> bool {
    match (Version::parse(remote), Version::parse(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

// ------------------------------------------------------------ релиз

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// как в теге: "v2.0.3"
    pub tag: String,
    /// без «v»: "2.0.3"
    pub version: String,
    pub name: String,
    /// описание релиза (markdown как есть, без \r)
    pub body: String,
    pub page: String,
    /// архив `*windows-x64.zip`
    pub zip: Option<Asset>,
    /// `<архив>.sha256`
    pub sha256: Option<Asset>,
}

/// Разбор ответа /releases/latest. Черновики и предварительные выпуски не предлагаем.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| tf!("ответ GitHub не разобран: {e}", "could not parse the GitHub reply: {e}"))?;
    if let Some(msg) = v.get("message").and_then(Value::as_str).filter(|_| v.get("tag_name").is_none()) {
        return Err(tf!("GitHub ответил: {msg}", "GitHub replied: {msg}"));
    }
    let tag = v.get("tag_name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    Version::parse(&tag).ok_or_else(|| tf!("непонятный номер версии «{tag}»", "unknown version tag “{tag}”"))?;
    if v.get("draft").and_then(Value::as_bool).unwrap_or(false) || v.get("prerelease").and_then(Value::as_bool).unwrap_or(false) {
        return Err(t!("последний релиз — черновик или предварительный", "the latest release is a draft or a pre-release").into());
    }
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(&tag).to_string();
    let assets: Vec<Asset> = v.get("assets").and_then(Value::as_array).map(|a| {
        a.iter().filter_map(|x| Some(Asset {
            name: x.get("name")?.as_str()?.to_string(),
            url: x.get("browser_download_url")?.as_str()?.to_string(),
            size: x.get("size").and_then(Value::as_u64).unwrap_or(0),
        })).collect()
    }).unwrap_or_default();
    let zips: Vec<&Asset> = assets.iter().filter(|a| a.name.to_lowercase().ends_with("windows-x64.zip")).collect();
    // несколько архивов — берём тот, где в имени номер версии
    let zip = zips.iter().find(|a| a.name.contains(&version)).or(zips.first()).map(|a| (*a).clone());
    let sha256 = zip.as_ref().and_then(|z| {
        let want = format!("{}.sha256", z.name).to_lowercase();
        assets.iter().find(|a| a.name.to_lowercase() == want).cloned()
    });
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Ok(Release { tag: tag.clone(), version, name: s("name"), body: s("body").replace('\r', ""), page: s("html_url"), zip, sha256 })
}

/// Описание релиза для окна: без разметки markdown (**, заголовки #, «- » → «• »), не длиннее
/// `limit` символов, с многоточием.
pub fn short_body(body: &str, limit: usize) -> String {
    let plain: Vec<String> = body.lines().map(|l| {
        let l = l.replace("**", "").replace("__", "").replace('`', "");
        let t = l.trim_start();
        if let Some(h) = t.strip_prefix('#') {
            h.trim_start_matches('#').trim().to_string()
        } else if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            format!("• {item}")
        } else {
            l.trim_end().to_string()
        }
    }).collect();
    let plain = plain.join("\n");
    let b = plain.trim();
    if b.chars().count() <= limit {
        return b.to_string();
    }
    let cut: String = b.chars().take(limit).collect();
    // по границе строки, если она недалеко
    let cut = match cut.rfind('\n') {
        Some(i) if i > cut.len() * 2 / 3 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{}\n…", cut.trim_end())
}

// ------------------------------------------------------------ контрольная сумма

/// Хеш из файла `.sha256`: «хеш  имя», «хеш *имя», просто «хеш» или вывод certutil. Имя, если указано,
/// должно совпадать с именем архива.
pub fn parse_sha256_file(text: &str, zip_name: &str) -> Result<String, String> {
    let is_hex64 = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        let mut it = line.split_whitespace();
        let Some(first) = it.next() else { continue };
        if !is_hex64(first) {
            continue;
        }
        let rest = line[first.len()..].trim().trim_start_matches('*').trim();
        if !rest.is_empty() && !rest.eq_ignore_ascii_case(zip_name) {
            return Err(tf!("файл суммы относится к другому архиву ({rest})", "the checksum file is for another archive ({rest})"));
        }
        return Ok(first.to_ascii_lowercase());
    }
    Err(t!("в файле суммы нет SHA-256", "the checksum file has no SHA-256").into())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn sha256_file(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Сверка архива с ожидаемой суммой.
pub fn verify_sha256(file: &Path, expected: &str) -> Result<(), String> {
    let got = sha256_file(file).map_err(|e| tf!("не прочитать {}: {e}", "cannot read {}: {e}", file.display()))?;
    if got.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(tf!("контрольная сумма не совпала: ожидалась {expected}, у скачанного {got}",
                "checksum mismatch: expected {expected}, downloaded file has {got}"))
    }
}

// ------------------------------------------------------------ распаковка

/// Имя из архива → безопасный относительный путь. `..`, абсолютные пути, буквы дисков и пустые — None.
/// Обратные косые (так пишет архивы старый PowerShell) считаются разделителями.
pub fn safe_rel_path(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.contains(':') || name.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        match part {
            "" | "." => continue,
            ".." => return None,
            p => out.push(p),
        }
    }
    // на всякий случай — проверка средствами std (Prefix/RootDir на Windows)
    if out.as_os_str().is_empty() || !out.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(out)
}

pub struct Extracted {
    /// распакованные файлы (пути относительно папки распаковки)
    pub files: Vec<PathBuf>,
    /// отброшенные имена с опасными путями
    pub skipped: Vec<String>,
}

/// Распаковать zip в `dest`, отбрасывая опасные пути.
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<Extracted, String> {
    let f = std::fs::File::open(zip_path).map_err(|e| tf!("не открыть архив: {e}", "cannot open the archive: {e}"))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| tf!("архив повреждён: {e}", "the archive is damaged: {e}"))?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut out = Extracted { files: vec![], skipped: vec![] };
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| tf!("архив повреждён: {e}", "the archive is damaged: {e}"))?;
        let raw = e.name().map(|n| n.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(e.name_raw()).into_owned());
        let Some(rel) = safe_rel_path(&raw) else {
            out.skipped.push(raw);
            continue;
        };
        if e.is_dir() || raw.ends_with('/') || raw.ends_with('\\') {
            continue;
        }
        if e.is_symlink() {
            out.skipped.push(raw);
            continue;
        }
        let target = dest.join(&rel);
        if let Some(p) = target.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&target).map_err(|e| tf!("не записать {}: {e}", "cannot write {}: {e}", target.display()))?;
        std::io::copy(&mut e, &mut w).map_err(|e| tf!("архив повреждён ({raw}): {e}", "the archive is damaged ({raw}): {e}"))?;
        out.files.push(rel);
    }
    Ok(out)
}

/// Корень программы в распакованном: папка, где лежит svinoponos.exe (в релизе это `SvinoPonos-x.y.z/`).
/// Возвращает корень и файлы относительно него.
pub fn find_root(files: &[PathBuf]) -> Option<(PathBuf, Vec<PathBuf>)> {
    let exe = files.iter()
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(EXE_NAME)))
        .min_by_key(|p| p.components().count())?;
    let root = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let inner = files.iter().filter_map(|p| p.strip_prefix(&root).ok().map(Path::to_path_buf)).collect();
    Some((root, inner))
}

/// Какие файлы из архива ставить: всё, кроме папок пользователя (`data/`, `profiles/`, `update/`)
/// и файлов `*.old`.
pub fn files_to_install(files: &[PathBuf]) -> Vec<PathBuf> {
    files.iter()
        .filter(|p| {
            let first = p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
            let protected = p.components().count() > 1 && PROTECTED.contains(&first.as_str());
            let old = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("old"));
            !protected && !old
        })
        .cloned()
        .collect()
}

// ------------------------------------------------------------ замена файлов

fn old_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// Поставить `files` из `src` в `dst`: существующие переименовываются в `*.old`, новые копируются.
/// Ошибка на любом шаге — всё откатывается. Возвращает список `*.old` (их удалит следующий запуск).
pub fn install(src: &Path, dst: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    install_with(src, dst, files, |a, b| std::fs::copy(a, b).map(|_| ()))
}

/// То же с подменяемым копированием (для проверки отката в тестах).
pub fn install_with(src: &Path, dst: &Path, files: &[PathBuf], mut copy: impl FnMut(&Path, &Path) -> std::io::Result<()>)
    -> Result<Vec<PathBuf>, String> {
    // (куда поставили, куда отложили прежний файл)
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = vec![];
    let mut made_dirs: Vec<PathBuf> = vec![];
    let mut step = |rel: &Path, done: &mut Vec<(PathBuf, Option<PathBuf>)>, made_dirs: &mut Vec<PathBuf>| -> Result<(), String> {
        let from = src.join(rel);
        let to = dst.join(rel);
        if let Some(parent) = to.parent().filter(|p| !p.exists()) {
            // запоминаем самую верхнюю созданную папку, чтобы убрать её при откате
            let mut top = parent.to_path_buf();
            while let Some(up) = top.parent().filter(|u| !u.exists() && u.starts_with(dst)) {
                top = up.to_path_buf();
            }
            std::fs::create_dir_all(parent).map_err(|e| tf!("не создать папку {}: {e}", "cannot create folder {}: {e}", parent.display()))?;
            made_dirs.push(top);
        }
        let mut old = None;
        if to.exists() {
            let o = old_path(&to);
            if o.exists() {
                std::fs::remove_file(&o).map_err(|e| tf!("не удалить {}: {e}", "cannot remove {}: {e}", o.display()))?;
            }
            std::fs::rename(&to, &o).map_err(|e| tf!("не переименовать {}: {e}", "cannot rename {}: {e}", to.display()))?;
            old = Some(o);
        }
        done.push((to.clone(), old));
        copy(&from, &to).map_err(|e| tf!("не скопировать {}: {e}", "cannot copy {}: {e}", rel.display()))
    };
    for rel in files {
        if let Err(e) = step(rel, &mut done, &mut made_dirs) {
            let rb = rollback(&done, &made_dirs);
            return Err(if rb.is_empty() {
                tf!("{e}\nВсё возвращено как было.", "{e}\nEverything was restored.")
            } else {
                tf!("{e}\nОткат не до конца: {}", "{e}\nRollback incomplete: {}", rb.join("; "))
            });
        }
    }
    Ok(done.into_iter().filter_map(|(_, o)| o).collect())
}

/// Вернуть всё как было. Возвращает ошибки отката (пусто — всё вернулось).
fn rollback(done: &[(PathBuf, Option<PathBuf>)], made_dirs: &[PathBuf]) -> Vec<String> {
    let mut errs = vec![];
    for (to, old) in done.iter().rev() {
        if to.exists() {
            if let Err(e) = std::fs::remove_file(to) {
                errs.push(format!("{}: {e}", to.display()));
                continue;
            }
        }
        if let Some(o) = old {
            if let Err(e) = std::fs::rename(o, to) {
                errs.push(format!("{}: {e}", o.display()));
            }
        }
    }
    for d in made_dirs.iter().rev() {
        let _ = std::fs::remove_dir_all(d);
    }
    errs
}

/// Запомнить `*.old` для удаления при следующем запуске.
pub fn write_old_list(update_dir: &Path, olds: &[PathBuf]) -> std::io::Result<()> {
    std::fs::create_dir_all(update_dir)?;
    let text: String = olds.iter().map(|p| format!("{}\n", p.display())).collect();
    std::fs::write(update_dir.join(OLD_LIST), text)
}

/// Уборка после обновления: удалить `*.old` из списка (и `svinoponos.exe.old`) и папку `update/`.
/// Удаляются только файлы с окончанием `.old` внутри `program_dir`. Что не удалилось (старый процесс
/// ещё не закрылся) — остаётся в списке до следующего раза. Возвращает, сколько файлов осталось.
pub fn cleanup(program_dir: &Path) -> usize {
    let upd = program_dir.join(UPDATE_DIR);
    let mut olds: Vec<PathBuf> = std::fs::read_to_string(upd.join(OLD_LIST)).unwrap_or_default()
        .lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect();
    olds.push(program_dir.join(format!("{EXE_NAME}.old")));
    let mut left = vec![];
    for p in olds {
        let ok_name = p.extension().is_some_and(|e| e == "old");
        if !ok_name || !p.starts_with(program_dir) || !p.exists() {
            continue;
        }
        if std::fs::remove_file(&p).is_err() {
            left.push(p);
        }
    }
    if upd.exists() {
        let _ = std::fs::remove_dir_all(&upd);
        if !left.is_empty() {
            let _ = write_old_list(&upd, &left);
        }
    }
    left.len()
}

/// Уборка в фоне с повторами: при перезапуске старый процесс ещё несколько секунд держит свой exe.
pub fn cleanup_in_background(program_dir: PathBuf) {
    if !program_dir.join(UPDATE_DIR).exists() && !program_dir.join(format!("{EXE_NAME}.old")).exists() {
        return;
    }
    let _ = std::thread::Builder::new().name("update-cleanup".into()).spawn(move || {
        for _ in 0..15 {
            if cleanup(&program_dir) == 0 {
                crate::perf::log("обновление: старые файлы убраны");
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        crate::perf::log("обновление: часть *.old не удалилась, повторю при следующем запуске");
    });
}

// ------------------------------------------------------------ сеть

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    // ring помечен устаревшим только из-за отсутствия постквантового обмена ключами; для скачивания
    // открытого релиза это неважно (архив ещё и сверяется по SHA-256), а aws-lc на Windows без CMake не собрать
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        // сертификаты проверяет сама система (хранилище Windows): так работают и антивирусы/прокси со своим корнем
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    ureq::Agent::config_builder()
        .user_agent(format!("SvinoPonos/{}", current_version()))
        .tls_config(tls)
        .https_only(true)
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn net_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) =>
            t!("GitHub временно ограничил запросы, попробуйте позже", "GitHub is rate-limiting requests, try again later").into(),
        ureq::Error::StatusCode(404) => t!("релизов не найдено", "no releases found").into(),
        ureq::Error::StatusCode(c) => tf!("GitHub ответил кодом {c}", "GitHub replied with code {c}"),
        ureq::Error::Timeout(_) => t!("нет ответа от GitHub (таймаут)", "GitHub did not answer (timeout)").into(),
        other => tf!("нет связи с GitHub: {other}", "cannot reach GitHub: {other}"),
    }
}

/// Последний релиз с GitHub (одна короткая просьба к api.github.com, таймаут 10 с).
pub fn fetch_latest() -> Result<Release, String> {
    let a = agent(Some(Duration::from_secs(10)));
    let mut r = a.get(LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(net_err)?;
    let text = r.body_mut().with_config().limit(2 * 1024 * 1024).read_to_string().map_err(net_err)?;
    parse_release(&text)
}

/// Ход скачивания для окна: скачано / всего (0 — неизвестно), флаг отмены.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

fn check_url(url: &str) -> Result<(), String> {
    if url.starts_with(DOWNLOAD_PREFIX) {
        Ok(())
    } else {
        Err(tf!("неожиданный адрес файла релиза: {url}", "unexpected release file address: {url}"))
    }
}

/// Скачать файл релиза целиком в память (для маленьких — файла суммы).
pub fn download_small(url: &str) -> Result<String, String> {
    check_url(url)?;
    let mut r = agent(Some(Duration::from_secs(30))).get(url).call().map_err(net_err)?;
    r.body_mut().with_config().limit(64 * 1024).read_to_string().map_err(net_err)
}

/// Скачать файл релиза в `dest` (через `<dest>.part`) с ходом в `prog`.
pub fn download(url: &str, dest: &Path, prog: &Progress) -> Result<(), String> {
    check_url(url)?;
    // общий таймаут не ставим (архив большой), но соединение и ответ — с таймаутами
    let a = agent(None);
    let r = a.get(url).call().map_err(net_err)?;
    let total = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    prog.total.store(total, Ordering::Relaxed);
    let part = dest.with_extension("part");
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d).map_err(|e| tf!("не создать папку {}: {e}", "cannot create folder {}: {e}", d.display()))?;
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part)
        .map_err(|e| tf!("не записать {}: {e}", "cannot write {}: {e}", part.display()))?);
    let mut body = r.into_body();
    let mut rd = body.with_config().limit(512 * 1024 * 1024).reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    let res = loop {
        if prog.cancel.load(Ordering::Relaxed) {
            break Err(t!("скачивание отменено", "download cancelled").to_string());
        }
        match rd.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                if let Err(e) = out.write_all(&buf[..n]) {
                    break Err(tf!("не записать {}: {e}", "cannot write {}: {e}", part.display()));
                }
                done += n as u64;
                prog.done.store(done, Ordering::Relaxed);
            }
            Err(e) => break Err(tf!("связь прервалась: {e}", "connection lost: {e}")),
        }
    };
    let res = res.and_then(|_| out.flush().map_err(|e| e.to_string()));
    drop(out);
    if res.is_ok() && total > 0 && done != total {
        let _ = std::fs::remove_file(&part);
        return Err(tf!("скачано {done} из {total} байт", "downloaded {done} of {total} bytes"));
    }
    match res {
        Ok(()) => std::fs::rename(&part, dest).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

// ------------------------------------------------------------ всё вместе

/// Скачать, проверить, распаковать и поставить релиз в `program_dir`. Возвращает путь нового exe.
/// Ход скачивания — в `prog`; `stage` получает название текущего шага.
pub fn update_to(rel: &Release, program_dir: &Path, prog: &Progress, stage: &dyn Fn(&'static str)) -> Result<PathBuf, String> {
    let zip = rel.zip.as_ref().ok_or_else(|| t!("в релизе нет архива для Windows", "the release has no Windows archive").to_string())?;
    let sha = rel.sha256.as_ref().ok_or_else(|| t!(
        "к релизу не приложен файл контрольной суммы (.sha256) — без проверки обновление не ставится. Скачайте архив со страницы релиза вручную.",
        "the release has no checksum file (.sha256), so the update is not installed without verification. Download the archive from the release page manually.").to_string())?;
    let upd = program_dir.join(UPDATE_DIR);
    // остатки прошлой попытки
    let _ = std::fs::remove_dir_all(upd.join("unpacked"));
    stage(t!("Проверяю контрольную сумму…", "Fetching the checksum…"));
    let expected = parse_sha256_file(&download_small(&sha.url)?, &zip.name)?;
    stage(t!("Скачиваю…", "Downloading…"));
    let zip_path = upd.join(&zip.name);
    download(&zip.url, &zip_path, prog)?;
    stage(t!("Проверяю архив…", "Verifying the archive…"));
    if let Err(e) = verify_sha256(&zip_path, &expected) {
        let _ = std::fs::remove_file(&zip_path);
        return Err(e);
    }
    stage(t!("Распаковываю…", "Unpacking…"));
    let unpacked = upd.join("unpacked");
    let ex = extract_zip(&zip_path, &unpacked)?;
    if !ex.skipped.is_empty() {
        crate::perf::log(&format!("обновление: отброшены пути из архива: {:?}", ex.skipped));
    }
    let (root, files) = find_root(&ex.files).ok_or_else(|| tf!("в архиве нет {EXE_NAME}", "{EXE_NAME} is missing from the archive"))?;
    let files = files_to_install(&files);
    stage(t!("Заменяю файлы…", "Replacing files…"));
    let olds = install(&unpacked.join(&root), program_dir, &files)?;
    let _ = write_old_list(&upd, &olds);
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_dir_all(&unpacked);
    crate::perf::log(&format!("обновление до {} поставлено: файлов {}", rel.version, files.len()));
    Ok(program_dir.join(EXE_NAME))
}
