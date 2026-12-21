//! Позиция по мини-карте на скриншотах:  svinoponos-locate <папка тайлов> <скрин.png>...
//! Для каждого скриншота: поиск по всей карте и повторный поиск рядом с найденным (как при движении).

use std::path::PathBuf;
use std::time::Instant;

use svinoponos::config::Config;
use svinoponos::frame::Frame;
use svinoponos::locator::{Geometry, Locator, Reference};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tiles = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("data/map"));
    let t = Instant::now();
    let reference = match Reference::load(&tiles) {
        Ok(r) => r,
        Err(e) => {
            println!("[FAIL] эталон: {e}");
            std::process::exit(1);
        }
    };
    println!("[OK]   эталонная карта за {:.0} мс", t.elapsed().as_secs_f64() * 1000.0);
    let cfg = Config::open(std::env::temp_dir().join("svinoponos-locate-config.json"));
    let (reg, gx, gy, gr) = cfg.minimap_capture();
    let mut loc = Locator::new(reference, Geometry { radius: gr as f32, ..Geometry::default() });
    // --track: кадры идут подряд, как в игре (поиск рядом с прошлой позицией); вывод CSV
    // --fullmap: кадры с открытой большой картой (M); вывод CSV
    if args.iter().any(|a| a == "--fullmap") {
        println!("file,x,y,scale,score,second,ms,accepted");
        for p in args[2..].iter().filter(|a| !a.starts_with("--")) {
            let Ok(shot) = Frame::load(&PathBuf::from(p)) else { continue };
            let name = PathBuf::from(p).file_name().unwrap().to_string_lossy().to_string();
            match svinoponos::fullmap::locate(&loc.reference, &shot) {
                Some(f) => println!("{name},{:.1},{:.1},{:.3},{:.3},{:.3},{:.0},{}", f.x, f.y, f.scale, f.score, f.second, f.ms, f.accepted()),
                None => println!("{name},,,,,,,false"),
            }
        }
        return;
    }
    // --fresh: каждый кадр ищется по всей карте заново (для проверки порогов)
    let fresh = args.iter().any(|a| a == "--fresh");
    let track = fresh || args.iter().any(|a| a == "--track");
    let files: Vec<&String> = args[2..].iter().filter(|a| !a.starts_with("--")).collect();
    if track {
        println!("file,x,y,heading,score,ms,ring,second,global");
        for p in files {
            let Ok(shot) = Frame::load(&PathBuf::from(p)) else { continue };
            let s = (shot.w as f64 / 1920.0).min(shot.h as f64 / 1080.0);
            let (x, y, w, h) = reg.scaled(0, 0, shot.w as i64, shot.h as i64);
            let crop = shot.crop(x as usize, y as usize, (x + w) as usize, (y + h) as usize);
            if fresh {
                loc.reset();
            }
            let r = loc.locate(&crop, gx as f32, gy as f32, s as f32, None);
            let name = PathBuf::from(p).file_name().unwrap().to_string_lossy().to_string();
            match &r.pose {
                Some(q) => println!("{name},{:.1},{:.1},{:.1},{:.3},{:.1},{},{:.3},{}", q.x, q.y, q.heading.unwrap_or(0.0), r.score, r.ms, r.ring_visible, r.second, r.global),
                None => println!("{name},,,,{:.3},{:.1},{},{:.3},{}", r.score, r.ms, r.ring_visible, r.second, r.global),
            }
        }
        return;
    }
    for p in files {
        let shot = match Frame::load(&PathBuf::from(p)) {
            Ok(f) => f,
            Err(e) => {
                println!("[--]   {p}: {e}");
                continue;
            }
        };
        let s = (shot.w as f64 / 1920.0).min(shot.h as f64 / 1080.0);
        let (x, y, w, h) = reg.scaled(0, 0, shot.w as i64, shot.h as i64);
        let crop = shot.crop(x as usize, y as usize, (x + w) as usize, (y + h) as usize);
        loc.reset();
        let first = loc.locate(&crop, gx as f32, gy as f32, s as f32, None);
        let again = loc.locate(&crop, gx as f32, gy as f32, s as f32, None);
        let fmt = |r: &svinoponos::locator::LocateResult| match &r.pose {
            Some(p) => format!("{:.0}, {:.0}, камера {:.0}° (совпадение {:.2}, {:.0} мс)", p.x, p.y, p.heading.unwrap_or(0.0), r.score, r.ms),
            None => format!("{} ({:.0} мс)", r.status, r.ms),
        };
        let name = PathBuf::from(p).file_name().unwrap().to_string_lossy().to_string();
        println!("[{}]   {name}: {} | рядом с прошлой: {}", if first.pose.is_some() { "OK" } else { "--" }, fmt(&first), fmt(&again));
    }
}
