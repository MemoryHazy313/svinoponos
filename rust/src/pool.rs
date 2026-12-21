//! Постоянный пул из 2–3 потоков с пониженным приоритетом для поиска по карте.
//!
//! Раньше каждый поиск запускал новые потоки (`thread::scope`): до 300 запусков на один поиск по всей
//! карте, и все с обычным приоритетом — они отнимали ядра у игры. Здесь потоки создаются один раз.
//! Вызывающий поток тоже работает (берёт часть 0) и ждёт, пока все части будут готовы, поэтому
//! задания могут ссылаться на данные со стека вызывающего.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Pool {
    tx: Mutex<Sender<Job>>,
    size: usize,
}

static POOL: OnceLock<Option<Pool>> = OnceLock::new();

/// Сколько помощников: на одно ядро меньше, чем у процессора, но не больше трёх.
fn helpers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).min(3)
}

fn pool() -> Option<&'static Pool> {
    POOL.get_or_init(|| {
        let n = helpers();
        if n == 0 {
            return None;
        }
        let (tx, rx) = channel::<Job>();
        let rx: Arc<Mutex<Receiver<Job>>> = Arc::new(Mutex::new(rx));
        let mut started = 0;
        for i in 0..n {
            let rx = rx.clone();
            let ok = std::thread::Builder::new()
                .name(format!("map-search-{i}"))
                .spawn(move || {
                    crate::winapi::lower_thread_priority(-1);
                    loop {
                        let job = rx.lock().unwrap().recv();
                        match job {
                            Ok(j) => j(),
                            Err(_) => break,
                        }
                    }
                })
                .is_ok();
            if ok {
                started += 1;
            }
        }
        (started > 0).then(|| Pool { tx: Mutex::new(tx), size: started })
    })
    .as_ref()
}

/// Сколько частей имеет смысл давать в `run` (помощники + вызывающий поток).
pub fn parts() -> usize {
    pool().map_or(1, |p| p.size + 1)
}

/// Выполняет f(0), f(1), …, f(parts − 1) — часть 0 в текущем потоке, остальные в пуле — и возвращает
/// результаты по порядку частей. Возвращается только после того, как все части закончены.
pub fn run<T: Send + 'static>(parts: usize, f: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    let Some(p) = pool().filter(|_| parts > 1) else {
        return (0..parts).map(f).collect();
    };
    // SAFETY: ссылка живёт только до конца этой функции — ниже ждём ответа от каждой отправленной части
    // (даже если какая-то упала), и после ответа задание к `f` больше не обращается.
    let fs: &'static (dyn Fn(usize) -> T + Sync) = unsafe { std::mem::transmute(f) };
    let (rtx, rrx) = channel::<(usize, std::thread::Result<T>)>();
    let mut sent = 0;
    {
        let tx = p.tx.lock().unwrap();
        for i in 1..parts {
            let rtx = rtx.clone();
            let job: Job = Box::new(move || {
                let r = catch_unwind(AssertUnwindSafe(|| fs(i)));
                let _ = rtx.send((i, r));
            });
            match tx.send(job) {
                Ok(()) => sent += 1,
                Err(e) => {
                    // пул закрыт — выполнить здесь
                    (e.0)();
                    sent += 1;
                }
            }
        }
    }
    drop(rtx);
    let mine = catch_unwind(AssertUnwindSafe(|| f(0)));
    let mut out: Vec<Option<std::thread::Result<T>>> = (0..parts).map(|_| None).collect();
    out[0] = Some(mine);
    for _ in 0..sent {
        let (i, r) = rrx.recv().expect("поток пула пропал, не ответив");
        out[i] = Some(r);
    }
    out.into_iter()
        .map(|r| match r.expect("часть не выполнена") {
            Ok(v) => v,
            Err(e) => resume_unwind(e),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parts_in_order_and_borrowing() {
        let data: Vec<u64> = (0..1000).collect();
        let n = super::parts().max(3);
        let r = super::run(n, &|i| data.iter().skip(i).step_by(n).sum::<u64>());
        assert_eq!(r.len(), n);
        assert_eq!(r.iter().sum::<u64>(), data.iter().sum::<u64>());
        assert_eq!(r[0], data.iter().step_by(n).sum::<u64>());
    }
}
