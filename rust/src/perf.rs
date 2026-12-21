//! Замеры этапов и журнал программы. Раз в 10 секунд — строка «perf» с числами (без картинок и сети).

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const REPORT_EVERY: f64 = 10.0;

struct Acc {
    sum: f64,
    n: u64,
    max: f64,
}

pub struct PerfStats {
    inner: Mutex<(BTreeMap<String, Acc>, Instant)>,
}

pub static STATS: LazyLock<PerfStats> = LazyLock::new(|| PerfStats { inner: Mutex::new((BTreeMap::new(), Instant::now())) });

impl PerfStats {
    pub fn add(&self, name: &str, ms: f64) {
        let mut g = self.inner.lock().unwrap();
        let a = g.0.entry(name.to_string()).or_insert(Acc { sum: 0.0, n: 0, max: 0.0 });
        a.sum += ms;
        a.n += 1;
        a.max = a.max.max(ms);
    }

    pub fn count(&self, name: &str) {
        self.add(name, 0.0);
    }

    /// Строка отчёта, если с прошлого прошло 10 с.
    pub fn maybe_report(&self) -> Option<String> {
        let mut g = self.inner.lock().unwrap();
        let wall = g.1.elapsed().as_secs_f64();
        if wall < REPORT_EVERY {
            return None;
        }
        let acc = std::mem::take(&mut g.0);
        g.1 = Instant::now();
        let parts: Vec<String> = acc
            .iter()
            .map(|(k, a)| {
                let rate = a.n as f64 / wall;
                if a.sum > 0.0 {
                    format!("{k}: {rate:.1}/с ≈{:.1} мс (макс {:.0})", a.sum / a.n as f64, a.max)
                } else {
                    format!("{k}: {rate:.1}/с")
                }
            })
            .collect();
        let line = format!("perf · {}", parts.join(" · "));
        log(&line);
        Some(line)
    }
}

static LOG: LazyLock<Mutex<Option<std::fs::File>>> = LazyLock::new(|| {
    let p = crate::paths::app_dir().join("svinoponos_rust.log");
    Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(p).ok())
});

/// Строка в журнал %LOCALAPPDATA%\SvinoPonos\svinoponos_rust.log (свой файл, чтобы не мешать Python-версии).
pub fn log(line: &str) {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    if let Some(f) = LOG.lock().unwrap().as_mut() {
        let _ = writeln!(f, "{stamp} {line}");
    }
}

/// Сколько потоков отдавать распознаванию: как профиль «авто» в Python-версии.
pub fn ocr_threads() -> usize {
    match std::thread::available_parallelism().map_or(4, |n| n.get()) {
        n if n <= 8 => 1,
        _ => 2,
    }
}
