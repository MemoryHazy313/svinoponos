//! Чтение ответов сайтов из дискового кэша браузеров (только чтение, только в памяти).
//!
//! «Обновить точки и карту» не скачивает ничего само: берём то, что браузер пользователя уже сохранил,
//! когда тот открывал сайты карт. Поддерживаются:
//! * Chromium (Chrome, Edge, Яндекс, Brave, Opera / Opera GX, Vivaldi, Chromium): `Cache/Cache_Data`
//!   в формате Simple Cache (`<16 hex>_0`) и в старом формате Blockfile (`index`, `data_0..3`, `f_*`),
//!   а также `Service Worker/CacheStorage` (тот же Simple Cache);
//! * Firefox: `cache2/entries/*` (ключ и метаданные в конце файла после тела).
//!
//! Приватность: кэш хранит всё, что человек смотрел в интернете. Здесь читается только ключ (URL)
//! каждой записи; тело и заголовки читаются лишь у записей, чей URL подходит под запрошенные шаблоны,
//! остальное сразу отбрасывается. В папки браузеров ничего не пишется, файлы открываются только на чтение.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Файлы кэша больше этого не читаем.
pub const MAX_FILE: u64 = 64 << 20;
/// Предел распакованного тела (защита от «бомб»).
pub const MAX_DECODED: u64 = 128 << 20;
/// Предел файла блоков с записями Blockfile (data_1).
const MAX_BLOCK_FILE: u64 = 256 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum CacheKind {
    /// папка Simple Cache или Blockfile (формат определяется по содержимому)
    Chromium,
    /// папка `cache2/entries` Firefox
    Firefox,
}

/// Папка кэша одного профиля браузера.
#[derive(Debug, Clone)]
pub struct CacheRoot {
    pub browser: String,
    pub profile: String,
    pub path: PathBuf,
    pub kind: CacheKind,
}

/// Найденный ответ сайта.
#[derive(Debug, Clone)]
pub struct CachedResponse {
    pub url: String,
    /// «Chrome», «Firefox», … и профиль: «Chrome (Profile 1)»
    pub browser: String,
    /// когда ответ попал в кэш (если известно; иначе время файла)
    pub modified: SystemTime,
    /// тело, уже распакованное из gzip / br / zstd / deflate
    pub body: Vec<u8>,
}

impl CachedResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

// ====================================================================== где искать

/// Все папки кэша известных браузеров на этом компьютере.
pub fn default_roots() -> Vec<CacheRoot> {
    let mut out = Vec::new();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    if let Some(l) = &local {
        for (name, rel) in [
            ("Chrome", "Google/Chrome/User Data"),
            ("Chrome Beta", "Google/Chrome Beta/User Data"),
            ("Edge", "Microsoft/Edge/User Data"),
            ("Yandex", "Yandex/YandexBrowser/User Data"),
            ("Brave", "BraveSoftware/Brave-Browser/User Data"),
            ("Vivaldi", "Vivaldi/User Data"),
            ("Chromium", "Chromium/User Data"),
            ("Opera", "Opera Software/Opera Stable"),
            ("Opera GX", "Opera Software/Opera GX Stable"),
        ] {
            chromium_roots(name, &l.join(rel), &mut out);
        }
        firefox_roots(&l.join("Mozilla/Firefox/Profiles"), &mut out);
    }
    if let Some(r) = &roaming {
        // Opera держит часть профиля в Roaming; кэш Firefox обычно в Local, но бывает и здесь
        chromium_roots("Opera", &r.join("Opera Software/Opera Stable"), &mut out);
        chromium_roots("Opera GX", &r.join("Opera Software/Opera GX Stable"), &mut out);
        firefox_roots(&r.join("Mozilla/Firefox/Profiles"), &mut out);
    }
    // Linux / macOS — для проверки вне Windows
    if local.is_none() {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let cache = home.join(".cache");
            for (name, rel) in [
                ("Chrome", "google-chrome"),
                ("Chromium", "chromium"),
                ("Edge", "microsoft-edge"),
                ("Yandex", "yandex-browser"),
                ("Brave", "BraveSoftware/Brave-Browser"),
                ("Vivaldi", "vivaldi"),
                ("Opera", "opera"),
            ] {
                chromium_roots(name, &cache.join(rel), &mut out);
            }
            firefox_roots(&cache.join("mozilla/firefox"), &mut out);
            firefox_roots(&home.join("Library/Caches/Firefox/Profiles"), &mut out);
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|r| seen.insert(r.path.clone()));
    out
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Папка «User Data» (или профиль Opera): сам корень, все подпапки-профили и `_side_profiles/*`.
pub fn chromium_roots(browser: &str, user_data: &Path, out: &mut Vec<CacheRoot>) {
    if !user_data.is_dir() {
        return;
    }
    let mut profiles = vec![user_data.to_path_buf()];
    profiles.extend(subdirs(user_data));
    profiles.extend(subdirs(&user_data.join("_side_profiles")));
    for prof in profiles {
        let pname = if prof == user_data { String::new() } else { dir_name(&prof) };
        for rel in ["Cache/Cache_Data", "Cache"] {
            let d = prof.join(rel);
            if d.is_dir() {
                out.push(CacheRoot { browser: browser.into(), profile: pname.clone(), path: d, kind: CacheKind::Chromium });
            }
        }
        // кэш сервис-воркеров: CacheStorage/<origin>/<uuid>/ — тот же Simple Cache
        let cs = prof.join("Service Worker/CacheStorage");
        for origin in subdirs(&cs) {
            for d in subdirs(&origin) {
                out.push(CacheRoot { browser: browser.into(), profile: pname.clone(), path: d, kind: CacheKind::Chromium });
            }
        }
    }
}

/// Папка Profiles Firefox: `<профиль>/cache2/entries`.
pub fn firefox_roots(profiles: &Path, out: &mut Vec<CacheRoot>) {
    for prof in subdirs(profiles) {
        let d = prof.join("cache2/entries");
        if d.is_dir() {
            out.push(CacheRoot { browser: "Firefox".into(), profile: dir_name(&prof), path: d, kind: CacheKind::Firefox });
        }
    }
}

// ====================================================================== поиск

/// URL подходит под шаблон: шаблон — начало адреса без схемы, напр. `silverpalace.gg/_nuxt/`
/// (`www.` у адреса не учитывается).
pub fn url_matches(url: &str, patterns: &[&str]) -> bool {
    let strip = |s: &str| -> String {
        let s = s.trim();
        let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
        s.strip_prefix("www.").unwrap_or(s).to_ascii_lowercase()
    };
    let u = strip(url);
    patterns.iter().any(|p| {
        let p = strip(p);
        !p.is_empty() && u.starts_with(&p)
    })
}

/// Ответы из кэша всех браузеров, чьи URL подходят под шаблоны; новые первыми.
pub fn find(patterns: &[&str]) -> Vec<CachedResponse> {
    find_in(&default_roots(), patterns)
}

/// То же по заданным папкам (для проверок).
pub fn find_in(roots: &[CacheRoot], patterns: &[&str]) -> Vec<CachedResponse> {
    let mut out = Vec::new();
    if patterns.is_empty() {
        return out;
    }
    let matches = |u: &str| url_matches(u, patterns);
    for root in roots {
        let label = if root.profile.is_empty() || root.profile == "Default" {
            root.browser.clone()
        } else {
            format!("{} ({})", root.browser, root.profile)
        };
        let raws = match root.kind {
            CacheKind::Firefox => scan_firefox(&root.path, &matches),
            CacheKind::Chromium => {
                if root.path.join("index").is_file() && root.path.join("data_1").is_file() {
                    scan_blockfile(&root.path, &matches)
                } else {
                    scan_simple(&root.path, &matches)
                }
            }
        };
        for r in raws {
            if let Some(body) = decode_body(&r.body, r.encoding.as_deref()) {
                if !body.is_empty() {
                    out.push(CachedResponse { url: r.url, browser: label.clone(), modified: r.modified, body });
                }
            }
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    // одинаковые ответы из одного браузера (кэш + CacheStorage) — один раз
    let mut seen = std::collections::HashSet::new();
    out.retain(|r| seen.insert((r.url.clone(), r.browser.clone(), r.body.len(), r.body.first().copied())));
    out
}

/// Запись кэша до распаковки.
struct Raw {
    url: String,
    modified: SystemTime,
    encoding: Option<String>,
    body: Vec<u8>,
}

// ====================================================================== заголовки и распаковка

/// URL из ключа записи Chromium: `1/0/_dk_https://a.com https://a.com https://a.com/x.js` → последний адрес.
pub fn chromium_key_url(key: &str) -> String {
    let last = key.trim_end_matches('\0').rsplit(' ').next().unwrap_or("");
    match last.find("http") {
        Some(i) => last[i..].to_string(),
        None => last.to_string(),
    }
}

/// URL из ключа Firefox: `a,~1234,:https://…` или `O^partitionKey=…,a,:https://…`.
pub fn firefox_key_url(key: &str) -> String {
    let key = key.trim_end_matches('\0');
    if let Some(i) = key.find(",:") {
        return key[i + 2..].to_string();
    }
    if let Some(s) = key.strip_prefix(':') {
        return s.to_string();
    }
    match key.find(":http") {
        Some(i) => key[i + 1..].to_string(),
        None => key.to_string(),
    }
}

/// Заголовки ответа (строки «Имя: значение» и строка статуса) из сырых байт:
/// в Chromium они разделены `\0`, в Firefox — `\r\n`.
fn parse_headers(raw: &[u8]) -> Option<(u16, HashMap<String, String>)> {
    let start = find_bytes(raw, b"HTTP/")?;
    let tail = &raw[start..];
    let end = find_bytes(tail, b"\0\0").unwrap_or(tail.len().min(64 * 1024));
    let text = String::from_utf8_lossy(&tail[..end]);
    let mut lines = text.split(['\0', '\n']).map(|l| l.trim_end_matches('\r'));
    let status_line = lines.next()?;
    let status = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut h = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            h.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Some((status, h))
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Распаковка по Content-Encoding (несколько через запятую — с конца). Без заголовка — по сигнатуре
/// gzip / zstd. Если распаковать не вышло, а сигнатуры нет — тело уже распаковано (CacheStorage).
pub fn decode_body(body: &[u8], encoding: Option<&str>) -> Option<Vec<u8>> {
    let mut encs: Vec<String> = encoding
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "identity")
        .collect();
    if encs.is_empty() {
        if body.starts_with(&[0x1f, 0x8b]) {
            encs.push("gzip".into());
        } else if body.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
            encs.push("zstd".into());
        }
    }
    let mut cur = body.to_vec();
    for enc in encs.iter().rev() {
        match decode_one(&cur, enc) {
            Some(d) => cur = d,
            None => {
                // заголовок говорит «сжато», а тело не распаковывается: принимаем, только если это текст
                let looks_text = cur.iter().take(512).all(|&b| b >= 0x09 && b != 0x7f || b >= 0x80);
                return looks_text.then_some(cur);
            }
        }
    }
    Some(cur)
}

fn read_limited(mut r: impl Read) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    r.by_ref().take(MAX_DECODED + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_DECODED).then_some(out)
}

fn decode_one(data: &[u8], enc: &str) -> Option<Vec<u8>> {
    match enc {
        "gzip" | "x-gzip" => read_limited(flate2::read::MultiGzDecoder::new(data)),
        "deflate" => read_limited(flate2::read::ZlibDecoder::new(data))
            .or_else(|| read_limited(flate2::read::DeflateDecoder::new(data))),
        "br" => read_limited(brotli_decompressor::Decompressor::new(data, 64 * 1024)),
        "zstd" => read_limited(ruzstd::decoding::StreamingDecoder::new(data).ok()?),
        _ => None,
    }
}

fn u32le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn u64le(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}
fn u32be(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn file_mtime(p: &Path) -> SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH)
}

fn read_at(f: &mut File, off: u64, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(off)).ok()?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn ok_status(status: u16) -> bool {
    status == 0 || (200..300).contains(&status)
}

// ====================================================================== Chromium Simple Cache

pub const SIMPLE_INITIAL_MAGIC: u64 = 0xfcfb_6d1b_a772_5c30;
pub const SIMPLE_FINAL_MAGIC: u64 = 0xf4fa_6f45_970d_41d8;
const SIMPLE_HEADER: usize = 24;
const SIMPLE_EOF: usize = 24;
const FLAG_HAS_KEY_SHA256: u32 = 2;

fn is_simple_name(name: &str) -> bool {
    name.len() == 18 && name.ends_with("_0") && name[..16].bytes().all(|b| b.is_ascii_hexdigit())
}

fn scan_simple(dir: &Path, matches: &dyn Fn(&str) -> bool) -> Vec<Raw> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| is_simple_name(&e.file_name().to_string_lossy()))
        .filter_map(|e| simple_entry(&e.path(), matches))
        .collect()
}

/// Файл `<hash>_0`: заголовок, ключ, поток 1 (тело), EOF1, поток 0 (заголовки HTTP), [SHA-256 ключа], EOF0.
fn simple_entry(path: &Path, matches: &dyn Fn(&str) -> bool) -> Option<Raw> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > MAX_FILE || len < (SIMPLE_HEADER + SIMPLE_EOF * 2) as u64 {
        return None;
    }
    let hdr = read_at(&mut f, 0, SIMPLE_HEADER)?;
    if u64le(&hdr, 0)? != SIMPLE_INITIAL_MAGIC {
        return None;
    }
    let key_len = u32le(&hdr, 12)? as usize;
    if key_len == 0 || key_len > 64 * 1024 || (SIMPLE_HEADER + key_len) as u64 > len {
        return None;
    }
    let key = read_at(&mut f, SIMPLE_HEADER as u64, key_len)?;
    let url = chromium_key_url(&String::from_utf8_lossy(&key));
    if !matches(&url) {
        return None; // чужую запись дальше не читаем
    }
    let all = read_at(&mut f, 0, len as usize)?;
    let n = all.len();
    let eof0 = n - SIMPLE_EOF;
    if u64le(&all, eof0)? != SIMPLE_FINAL_MAGIC {
        return None;
    }
    let flags = u32le(&all, eof0 + 8)?;
    let s0 = u32le(&all, eof0 + 16)? as usize;
    let sha = if flags & FLAG_HAS_KEY_SHA256 != 0 { 32 } else { 0 };
    let s0_start = eof0.checked_sub(sha + s0)?;
    let eof1 = s0_start.checked_sub(SIMPLE_EOF)?;
    if u64le(&all, eof1)? != SIMPLE_FINAL_MAGIC {
        return None;
    }
    let body_start = SIMPLE_HEADER + key_len;
    if eof1 < body_start {
        return None;
    }
    let (status, headers) = parse_headers(&all[s0_start..s0_start + s0]).unwrap_or((0, HashMap::new()));
    if !ok_status(status) {
        return None;
    }
    Some(Raw {
        url,
        modified: file_mtime(path),
        encoding: headers.get("content-encoding").cloned(),
        body: all[body_start..eof1].to_vec(),
    })
}

// ====================================================================== Chromium Blockfile

pub const INDEX_MAGIC: u32 = 0xC103_CAC3;
pub const BLOCK_MAGIC: u32 = 0xC104_CAC3;
pub const BLOCK_HEADER: usize = 8192;
const ENTRY_KEY_OFF: usize = 96;

/// Адрес CacheAddr → (файл, смещение, наибольшая длина).
fn cache_addr(addr: u32) -> Option<(String, u64, usize)> {
    if addr & 0x8000_0000 == 0 {
        return None;
    }
    let ftype = (addr >> 28) & 7;
    if ftype == 0 {
        return Some((format!("f_{:06x}", addr & 0x0FFF_FFFF), 0, MAX_FILE as usize));
    }
    let bs = match ftype {
        2 => 256,
        3 => 1024,
        4 => 4096,
        _ => return None,
    };
    let blocks = ((addr >> 24) & 3) as usize + 1;
    let file = (addr >> 16) & 0xff;
    let start = (addr & 0xffff) as u64;
    Some((format!("data_{file}"), BLOCK_HEADER as u64 + start * bs as u64, blocks * bs))
}

fn read_addr(dir: &Path, addr: u32, size: usize) -> Option<Vec<u8>> {
    let (name, off, max) = cache_addr(addr)?;
    if size > max || size as u64 > MAX_FILE {
        return None;
    }
    let mut f = File::open(dir.join(name)).ok()?;
    read_at(&mut f, off, size)
}

/// Записи (EntryStore, 256 байт на блок) лежат в файлах блоков по 256 байт — обычно data_1.
/// Индекс не нужен: просматриваем блоки подряд и берём те, что похожи на запись с URL-ключом.
fn scan_blockfile(dir: &Path, matches: &dyn Fn(&str) -> bool) -> Vec<Raw> {
    let mut out = Vec::new();
    let Ok(mut idx) = File::open(dir.join("index")) else { return out };
    match read_at(&mut idx, 0, 4) {
        Some(m) if u32le(&m, 0) == Some(INDEX_MAGIC) => {}
        _ => return out,
    }
    for n in 1..256u32 {
        let p = dir.join(format!("data_{n}"));
        let Ok(mut f) = File::open(&p) else {
            if n > 4 {
                break;
            }
            continue;
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len <= BLOCK_HEADER as u64 || len > MAX_BLOCK_FILE {
            continue;
        }
        let Some(h) = read_at(&mut f, 0, 16) else { continue };
        if u32le(&h, 0) != Some(BLOCK_MAGIC) || u32le(&h, 12) != Some(256) {
            continue;
        }
        let Some(data) = read_at(&mut f, 0, len as usize) else { continue };
        let mut off = BLOCK_HEADER;
        while off + 256 <= data.len() {
            if let Some(r) = block_entry(dir, &data, off, matches) {
                out.push(r);
            }
            off += 256;
        }
    }
    out
}

fn block_entry(dir: &Path, data: &[u8], off: usize, matches: &dyn Fn(&str) -> bool) -> Option<Raw> {
    let e = &data[off..];
    let state = u32le(e, 20)?;
    if state != 0 {
        return None;
    }
    let key_len = u32le(e, 32)? as usize;
    if key_len == 0 || key_len > 16 * 1024 {
        return None;
    }
    let long_key = u32le(e, 36)?;
    let key = if long_key == 0 {
        // ключ внутри записи (запись может занимать до 4 блоков подряд)
        let k = e.get(ENTRY_KEY_OFF..ENTRY_KEY_OFF + key_len)?;
        if ENTRY_KEY_OFF + key_len > 4 * 256 {
            return None;
        }
        k.to_vec()
    } else {
        if !(k_prefix_ok(e.get(ENTRY_KEY_OFF..ENTRY_KEY_OFF + 4)?) || e[ENTRY_KEY_OFF] == 0) {
            return None;
        }
        read_addr(dir, long_key, key_len)?
    };
    if !k_prefix_ok(&key) || key.iter().any(|&b| b < 0x20 && b != 0) {
        return None;
    }
    let url = chromium_key_url(&String::from_utf8_lossy(&key));
    if !matches(&url) {
        return None; // чужую запись дальше не читаем
    }
    let sizes = [u32le(e, 40)? as usize, u32le(e, 44)? as usize];
    let addrs = [u32le(e, 56)?, u32le(e, 60)?];
    let headers_raw = if sizes[0] > 0 { read_addr(dir, addrs[0], sizes[0]).unwrap_or_default() } else { Vec::new() };
    let body = if sizes[1] > 0 { read_addr(dir, addrs[1], sizes[1])? } else { return None };
    let (status, headers) = parse_headers(&headers_raw).unwrap_or((0, HashMap::new()));
    if !ok_status(status) {
        return None;
    }
    // creation_time: микросекунды от 1601-01-01
    let ct = u64le(e, 24)?;
    let modified = ct
        .checked_div(1_000_000)
        .and_then(|s| s.checked_sub(11_644_473_600))
        .filter(|&s| s > 0)
        .map(|s| UNIX_EPOCH + Duration::from_secs(s))
        .unwrap_or_else(|| file_mtime(&dir.join("index")));
    Some(Raw { url, modified, encoding: headers.get("content-encoding").cloned(), body })
}

fn k_prefix_ok(k: &[u8]) -> bool {
    k.starts_with(b"http") || k.starts_with(b"1/") || k.starts_with(b"_dk") || k.starts_with(b"0/")
}

// ====================================================================== Firefox cache2

const FF_CHUNK: u64 = 256 * 1024;

fn scan_firefox(dir: &Path, matches: &dyn Fn(&str) -> bool) -> Vec<Raw> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.len() == 40 && n.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .filter_map(|e| firefox_entry(&e.path(), matches))
        .collect()
}

/// Файл записи: тело, [4 байта хеш + 2 байта на каждый кусок 256 КБ], заголовок метаданных (BE),
/// ключ\0, пары «имя\0значение\0», в последних 4 байтах — смещение метаданных (= длина тела).
fn firefox_entry(path: &Path, matches: &dyn Fn(&str) -> bool) -> Option<Raw> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if !(8..=MAX_FILE).contains(&len) {
        return None;
    }
    let meta_off = u32be(&read_at(&mut f, len - 4, 4)?, 0)? as u64;
    if meta_off >= len - 4 || len - 4 - meta_off > 4 << 20 {
        return None;
    }
    let meta = read_at(&mut f, meta_off, (len - 4 - meta_off) as usize)?;
    let chunks = meta_off.div_ceil(FF_CHUNK) as usize;
    let h = 4 + chunks * 2;
    let version = u32be(&meta, h)?;
    let hdr_len = match version {
        1 => 28,
        2 | 3 => 32,
        _ => return None,
    };
    let last_modified = u32be(&meta, h + 12)?;
    let key_size = u32be(&meta, h + 24)? as usize;
    let key_start = h + hdr_len;
    let key = meta.get(key_start..key_start + key_size)?;
    let url = firefox_key_url(&String::from_utf8_lossy(key));
    if !matches(&url) {
        return None; // чужую запись дальше не читаем
    }
    let mut elems: HashMap<String, String> = HashMap::new();
    let rest = meta.get(key_start + key_size + 1..).unwrap_or(&[]);
    let mut parts = rest.split(|&b| b == 0);
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        if k.is_empty() {
            break;
        }
        elems.insert(String::from_utf8_lossy(k).into_owned(), String::from_utf8_lossy(v).into_owned());
    }
    let (status, headers) = elems
        .get("response-head")
        .and_then(|s| parse_headers(s.as_bytes()))
        .unwrap_or((0, HashMap::new()));
    if !ok_status(status) {
        return None;
    }
    // «alt-data» (байткод JS и т.п.) лежит после тела: «1;<смещение>,<тип>»
    let mut body_len = meta_off;
    if let Some(alt) = elems.get("alt-data") {
        if let Some(o) = alt.split(';').nth(1).and_then(|s| s.split(',').next()).and_then(|s| s.parse::<u64>().ok()) {
            body_len = body_len.min(o);
        }
    }
    let body = read_at(&mut f, 0, body_len as usize)?;
    let modified = if last_modified > 0 {
        UNIX_EPOCH + Duration::from_secs(last_modified as u64)
    } else {
        file_mtime(path)
    };
    Some(Raw { url, modified, encoding: headers.get("content-encoding").cloned(), body })
}

// ====================================================================== проверки

#[cfg(test)]
pub(crate) mod testutil {
    //! Сборка синтетических кэшей разных форматов.
    use super::*;
    use std::io::Write;

    pub fn gzip(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    pub fn br(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
        w.write_all(data).unwrap();
        drop(w);
        out
    }

    pub fn zstd(data: &[u8]) -> Vec<u8> {
        ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
    }

    pub fn deflate(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    /// Заголовки как у Chromium (HttpResponseInfo: pickle с `\0`-строками).
    fn chromium_stream0(encoding: Option<&str>, status: u16) -> Vec<u8> {
        let mut h = format!("HTTP/1.1 {status} OK\0content-type: text/plain\0");
        if let Some(e) = encoding {
            h += &format!("content-encoding: {e}\0");
        }
        h += "\0";
        let mut s = Vec::new();
        s.extend_from_slice(&0u32.to_le_bytes()); // размер pickle (не проверяется)
        s.extend_from_slice(&0x1234u32.to_le_bytes()); // флаги
        s.extend_from_slice(&[0u8; 16]); // request/response time
        s.extend_from_slice(&(h.len() as u32).to_le_bytes());
        s.extend_from_slice(h.as_bytes());
        s
    }

    pub fn write_simple(dir: &Path, name: &str, key: &str, body: &[u8], encoding: Option<&str>, status: u16, sha: bool) {
        let mut f = Vec::new();
        f.extend_from_slice(&SIMPLE_INITIAL_MAGIC.to_le_bytes());
        f.extend_from_slice(&5u32.to_le_bytes());
        f.extend_from_slice(&(key.len() as u32).to_le_bytes());
        f.extend_from_slice(&0xdeadu32.to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes());
        f.extend_from_slice(key.as_bytes());
        f.extend_from_slice(body);
        let eof = |flags: u32, size: u32| {
            let mut e = Vec::new();
            e.extend_from_slice(&SIMPLE_FINAL_MAGIC.to_le_bytes());
            e.extend_from_slice(&flags.to_le_bytes());
            e.extend_from_slice(&0u32.to_le_bytes());
            e.extend_from_slice(&size.to_le_bytes());
            e.extend_from_slice(&0u32.to_le_bytes());
            e
        };
        f.extend(eof(1, 0));
        let s0 = chromium_stream0(encoding, status);
        f.extend_from_slice(&s0);
        if sha {
            f.extend_from_slice(&[7u8; 32]);
        }
        f.extend(eof(1 | if sha { FLAG_HAS_KEY_SHA256 } else { 0 }, s0.len() as u32));
        std::fs::write(dir.join(name), f).unwrap();
    }

    /// Blockfile: index, data_0 (пустой), data_1 (записи), data_2 (заголовки), f_* (тела).
    /// entries: (ключ, тело, кодировка, длинный ключ отдельным блоком)
    pub fn write_blockfile(dir: &Path, entries: &[(&str, Vec<u8>, Option<&str>)]) {
        let mut index = vec![0u8; 368 + 4 * 0x10000];
        index[..4].copy_from_slice(&INDEX_MAGIC.to_le_bytes());
        std::fs::write(dir.join("index"), index).unwrap();
        let header = |entry_size: u32, n: usize, bs: usize| {
            let mut v = vec![0u8; BLOCK_HEADER + n * bs];
            v[..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
            v[4..8].copy_from_slice(&0x20000u32.to_le_bytes());
            v[12..16].copy_from_slice(&entry_size.to_le_bytes());
            v
        };
        std::fs::write(dir.join("data_0"), header(36, 0, 36)).unwrap();
        let mut d1 = header(256, entries.len() * 4 + 2, 256);
        let mut d2 = header(1024, entries.len() * 2, 1024);
        // мусорный блок с незнакомым ключом в начале
        d1[BLOCK_HEADER + 32..BLOCK_HEADER + 36].copy_from_slice(&5u32.to_le_bytes());
        d1[BLOCK_HEADER + 96..BLOCK_HEADER + 101].copy_from_slice(b"zzzzz");
        let mut block = 1usize; // номер свободного блока в data_1
        for (i, (key, body, enc)) in entries.iter().enumerate() {
            let off = BLOCK_HEADER + block * 256;
            let e = &mut d1[off..off + 1024];
            e[24..32].copy_from_slice(&((1_700_000_000u64 + i as u64 * 10 + 11_644_473_600) * 1_000_000).to_le_bytes());
            e[32..36].copy_from_slice(&(key.len() as u32).to_le_bytes());
            let nblocks = if key.len() > 160 { 4 } else { 1 };
            if key.len() <= 1024 - ENTRY_KEY_OFF {
                e[ENTRY_KEY_OFF..ENTRY_KEY_OFF + key.len()].copy_from_slice(key.as_bytes());
            }
            // заголовки — в data_2 (блоки по 1 КБ)
            let s0 = chromium_stream0(*enc, 200);
            let b2 = i * 2;
            d2[BLOCK_HEADER + b2 * 1024..BLOCK_HEADER + b2 * 1024 + s0.len()].copy_from_slice(&s0);
            let a0: u32 = 0x8000_0000 | (3 << 28) | (2 << 16) | b2 as u32;
            // тело — во внешнем файле
            let fnum = 0x10 + i as u32;
            std::fs::write(dir.join(format!("f_{fnum:06x}")), body).unwrap();
            let a1: u32 = 0x8000_0000 | fnum;
            e[40..44].copy_from_slice(&(s0.len() as u32).to_le_bytes());
            e[44..48].copy_from_slice(&(body.len() as u32).to_le_bytes());
            e[56..60].copy_from_slice(&a0.to_le_bytes());
            e[60..64].copy_from_slice(&a1.to_le_bytes());
            block += nblocks;
        }
        std::fs::write(dir.join("data_1"), d1).unwrap();
        std::fs::write(dir.join("data_2"), d2).unwrap();
        std::fs::write(dir.join("data_3"), header(4096, 0, 4096)).unwrap();
    }

    pub fn write_firefox(dir: &Path, name: &str, key: &str, body: &[u8], encoding: Option<&str>, last_modified: u32,
                         alt: Option<&[u8]>) {
        let mut f = body.to_vec();
        let mut elems: Vec<(String, String)> = Vec::new();
        let mut head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n".to_string();
        if let Some(e) = encoding {
            head += &format!("Content-Encoding: {e}\r\n");
        }
        elems.push(("request-method".into(), "GET".into()));
        elems.push(("response-head".into(), head));
        if let Some(a) = alt {
            elems.push(("alt-data".into(), format!("1;{},javascript/moz-script", body.len())));
            f.extend_from_slice(a);
        }
        let meta_off = f.len() as u64;
        let chunks = meta_off.div_ceil(FF_CHUNK) as usize;
        f.extend_from_slice(&0xabcdu32.to_be_bytes());
        f.extend(std::iter::repeat_n(0u8, chunks * 2));
        for v in [3u32, 1, last_modified, last_modified, 0, 0, key.len() as u32, 0] {
            f.extend_from_slice(&v.to_be_bytes());
        }
        f.extend_from_slice(key.as_bytes());
        f.push(0);
        for (k, v) in elems {
            f.extend_from_slice(k.as_bytes());
            f.push(0);
            f.extend_from_slice(v.as_bytes());
            f.push(0);
        }
        f.extend_from_slice(&(meta_off as u32).to_be_bytes());
        std::fs::write(dir.join(name), f).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    const TEXT: &[u8] = b"const m=[{k:`chest1`,x:2100,y:2200,id:`t1`}]; // \xd0\xbf\xd1\x80\xd0\xb8\xd0\xb2\xd0\xb5\xd1\x82";

    fn root(path: &Path, kind: CacheKind, browser: &str) -> CacheRoot {
        CacheRoot { browser: browser.into(), profile: "Default".into(), path: path.into(), kind }
    }

    #[test]
    fn keys_and_patterns() {
        assert_eq!(
            chromium_key_url("1/0/_dk_https://silverpalace.gg https://silverpalace.gg https://silverpalace.gg/_nuxt/a.js"),
            "https://silverpalace.gg/_nuxt/a.js"
        );
        assert_eq!(chromium_key_url("https://a.com/x"), "https://a.com/x");
        assert_eq!(firefox_key_url("a,~1700000000,:https://a.com/x"), "https://a.com/x");
        assert_eq!(firefox_key_url("O^partitionKey=%28https%2Ca.com%29,a,:https://a.com/x?y"), "https://a.com/x?y");
        assert_eq!(firefox_key_url(":https://a.com/"), "https://a.com/");
        assert!(url_matches("https://www.silverpalace.gg/_nuxt/x.js", &["silverpalace.gg/_nuxt/"]));
        assert!(url_matches("https://silverpalace.gg/_nuxt/x.js", &["https://silverpalace.gg/_nuxt/"]));
        assert!(!url_matches("https://evil.com/?silverpalace.gg/_nuxt/", &["silverpalace.gg/_nuxt/"]));
        assert!(!url_matches("https://silverpalace.gg.evil.com/_nuxt/", &["silverpalace.gg/_nuxt/"]));
        assert!(!url_matches("https://a.com/", &[""]));
    }

    #[test]
    fn decoding() {
        for (enc, data) in [("gzip", gzip(TEXT)), ("br", br(TEXT)), ("zstd", zstd(TEXT)), ("deflate", deflate(TEXT))] {
            assert_eq!(decode_body(&data, Some(enc)).unwrap(), TEXT, "{enc}");
        }
        // без заголовка — по сигнатуре
        assert_eq!(decode_body(&gzip(TEXT), None).unwrap(), TEXT);
        assert_eq!(decode_body(&zstd(TEXT), None).unwrap(), TEXT);
        // двойное сжатие
        assert_eq!(decode_body(&br(&gzip(TEXT)), Some("gzip, br")).unwrap(), TEXT);
        // заголовок есть, а тело уже распаковано (CacheStorage)
        assert_eq!(decode_body(TEXT, Some("br")).unwrap(), TEXT);
        assert_eq!(decode_body(TEXT, Some("identity")).unwrap(), TEXT);
    }

    #[test]
    fn simple_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let key = |u: &str| format!("1/0/_dk_https://silverpalace.gg https://silverpalace.gg {u}");
        write_simple(d, "0123456789abcdef_0", &key("https://silverpalace.gg/_nuxt/a.js"), &br(TEXT), Some("br"), 200, true);
        write_simple(d, "1123456789abcdef_0", &key("https://silverpalace.gg/_nuxt/b.js"), &gzip(b"bbb"), Some("gzip"), 200, false);
        write_simple(d, "2123456789abcdef_0", &key("https://silverpalace.gg/_nuxt/c.js"), b"ccc", None, 404, false);
        write_simple(d, "3123456789abcdef_0", "https://private.example/secret", b"secret", None, 200, false);
        std::fs::write(d.join("4123456789abcdef_0"), b"garbage").unwrap();
        std::fs::write(d.join("index"), b"x").unwrap();
        let got = find_in(&[root(d, CacheKind::Chromium, "Chrome")], &["silverpalace.gg/_nuxt/"]);
        let mut urls: Vec<_> = got.iter().map(|r| (r.url.as_str(), r.body.as_slice())).collect();
        urls.sort();
        assert_eq!(urls, vec![("https://silverpalace.gg/_nuxt/a.js", TEXT), ("https://silverpalace.gg/_nuxt/b.js", &b"bbb"[..])]);
        assert_eq!(got[0].browser, "Chrome");
        assert!(find_in(&[root(d, CacheKind::Chromium, "Chrome")], &["private.example"]).len() == 1);
        assert!(find_in(&[root(d, CacheKind::Chromium, "Chrome")], &[]).is_empty());
    }

    #[test]
    fn blockfile_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let long = format!("1/0/_dk_https://silverpalacegame.wiki https://silverpalacegame.wiki https://silverpalacegame.wiki/data/map/city.json?v={}", "9".repeat(150));
        write_blockfile(
            d,
            &[
                ("https://other.example/page", b"private".to_vec(), None),
                (&long, gzip(TEXT), Some("gzip")),
                ("https://silverpalace.life/database/exploration/", br(b"<html>life</html>"), Some("br")),
            ],
        );
        let r = root(d, CacheKind::Chromium, "Edge");
        let got = find_in(&[r.clone()], &["silverpalacegame.wiki/data/map/city.json", "silverpalace.life/database/"]);
        assert_eq!(got.len(), 2);
        // новые первыми: у последней записи время больше
        assert_eq!(got[0].url, "https://silverpalace.life/database/exploration/");
        assert_eq!(got[0].body, b"<html>life</html>");
        assert!(got[1].url.ends_with(&"9".repeat(150)));
        assert_eq!(got[1].body, TEXT);
        assert_eq!(got[1].modified, UNIX_EPOCH + Duration::from_secs(1_700_000_010));
    }

    #[test]
    fn firefox_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let big: Vec<u8> = (0..300_000u32).map(|i| b"abcdefgh"[(i % 8) as usize]).collect();
        write_firefox(d, &"A".repeat(40), "a,:https://silverpalacetracker.com/api/map/silvernia/markers.json",
                      &gzip(&big), Some("gzip"), 1_700_000_500, None);
        write_firefox(d, &"B".repeat(40), "O^partitionKey=%28https%2Csilverpalace.gg%29,a,:https://silverpalace.gg/_nuxt/x.js",
                      &br(TEXT), Some("br"), 1_700_000_100, Some(b"BYTECODE"));
        write_firefox(d, &"C".repeat(40), ":https://private.example/", b"private", None, 1_700_000_900, None);
        std::fs::write(d.join("D".repeat(40)), b"\0\0\0\x05short").unwrap();
        let got = find_in(&[root(d, CacheKind::Firefox, "Firefox")], &["silverpalacetracker.com/api/", "silverpalace.gg/"]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].url, "https://silverpalacetracker.com/api/map/silvernia/markers.json");
        assert_eq!(got[0].body, big);
        assert_eq!(got[1].body, TEXT);
        assert_eq!(got[1].modified, UNIX_EPOCH + Duration::from_secs(1_700_000_100));
    }

    #[test]
    fn roots_discovery() {
        let tmp = tempfile::tempdir().unwrap();
        let ud = tmp.path().join("User Data");
        for p in ["Default/Cache/Cache_Data", "Profile 2/Cache/Cache_Data", "Profile 2/Service Worker/CacheStorage/abc/uuid1"] {
            std::fs::create_dir_all(ud.join(p)).unwrap();
        }
        let mut out = Vec::new();
        chromium_roots("Chrome", &ud, &mut out);
        let names: Vec<_> = out.iter().map(|r| (r.profile.as_str(), r.path.strip_prefix(&ud).unwrap().to_string_lossy().replace('\\', "/"))).collect();
        assert!(names.contains(&("Default", "Default/Cache/Cache_Data".into())));
        assert!(names.contains(&("Profile 2", "Profile 2/Service Worker/CacheStorage/abc/uuid1".into())));
        let ff = tmp.path().join("Profiles");
        std::fs::create_dir_all(ff.join("x.default-release/cache2/entries")).unwrap();
        let mut out = Vec::new();
        firefox_roots(&ff, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].profile, "x.default-release");
    }
}
