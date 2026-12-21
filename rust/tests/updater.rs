//! Обновление с GitHub: разбор релиза, версии, SHA-256, распаковка и замена файлов с откатом.
//! Сети здесь нет — только фикстуры и временные папки.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use svinoponos::updater::{self, Version};

fn fixture(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

// ------------------------------------------------------------ релиз

#[test]
fn release_with_checksum() {
    let r = updater::parse_release(&fixture("github_release.json")).unwrap();
    assert_eq!(r.tag, "v2.1.0");
    assert_eq!(r.version, "2.1.0");
    assert_eq!(r.page, "https://github.com/gtkdmg/svinoponos/releases/tag/v2.1.0");
    let zip = r.zip.unwrap();
    assert_eq!(zip.name, "SvinoPonos-2.1.0-windows-x64.zip");
    assert_eq!(zip.size, 31024704);
    assert!(zip.url.starts_with(updater::DOWNLOAD_PREFIX));
    assert_eq!(r.sha256.unwrap().name, "SvinoPonos-2.1.0-windows-x64.zip.sha256");
    assert!(!r.body.contains('\r'));
    assert!(r.body.contains("Что нового"));
}

#[test]
fn release_without_v_and_checksum() {
    let r = updater::parse_release(&fixture("github_release_nosha.json")).unwrap();
    assert_eq!(r.version, "2.0.2");
    assert!(r.zip.is_some());
    assert!(r.sha256.is_none());
}

#[test]
fn release_errors() {
    assert!(updater::parse_release(r#"{"message":"Not Found","documentation_url":"x"}"#).unwrap_err().contains("Not Found"));
    assert!(updater::parse_release(r#"{"tag_name":"nightly","assets":[]}"#).is_err());
    assert!(updater::parse_release(r#"{"tag_name":"v3.0.0","draft":true,"assets":[]}"#).is_err());
    assert!(updater::parse_release(r#"{"tag_name":"v3.0.0","prerelease":true,"assets":[]}"#).is_err());
    assert!(updater::parse_release("не json").is_err());
    let r = updater::parse_release(r#"{"tag_name":"v3.0.0","assets":[{"name":"src.tar.gz","browser_download_url":"u"}]}"#).unwrap();
    assert!(r.zip.is_none() && r.sha256.is_none());
}

#[test]
fn versions() {
    assert!(updater::is_newer("v2.0.3", "2.0.2"));
    assert!(updater::is_newer("2.0.10", "2.0.9"));
    assert!(updater::is_newer("V2.1", "2.0.9"));
    assert!(updater::is_newer("3.0.0", "2.99.99"));
    assert!(!updater::is_newer("v2.0.2", "2.0.2"));
    assert!(!updater::is_newer("2.0", "2.0.0"));
    assert!(!updater::is_newer("2.0.1", "2.0.2"));
    assert!(!updater::is_newer("2.1.0-beta", "2.1.0"));
    assert!(updater::is_newer("2.1.0", "2.1.0-beta"));
    assert!(updater::is_newer("2.1.0-rc.2", "2.1.0-rc.1"));
    assert!(!updater::is_newer("latest", "2.0.2"));
    assert!(!updater::is_newer("v", "2.0.2"));
    assert_eq!(Version::parse("v2.0.3+build7"), Some(Version { nums: vec![2, 0, 3], pre: None }));
    assert_eq!(Version::parse("2.0.x"), None);
    // своя версия разбирается
    assert!(Version::parse(updater::current_version()).is_some());
}

#[test]
fn body_is_shortened() {
    let long: String = (0..200).map(|i| format!("- пункт {i}\n")).collect();
    let s = updater::short_body(&long, 300);
    assert!(s.chars().count() <= 302);
    assert!(s.ends_with('…'));
    assert_eq!(updater::short_body("  коротко \n", 300), "коротко");
    assert_eq!(updater::short_body("## Что нового\n- **быстрее**\n* `код`", 300), "Что нового\n• быстрее\n• код");
}

// ------------------------------------------------------------ SHA-256

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn checksum_file_formats() {
    let z = "SvinoPonos-2.1.0-windows-x64.zip";
    assert_eq!(updater::parse_sha256_file(&format!("{ABC}  {z}\n"), z).unwrap(), ABC);
    assert_eq!(updater::parse_sha256_file(&format!("{ABC} *{z}"), z).unwrap(), ABC);
    assert_eq!(updater::parse_sha256_file(ABC, z).unwrap(), ABC);
    assert_eq!(updater::parse_sha256_file(&format!("\u{feff}{}\r\n", ABC.to_uppercase()), z).unwrap(), ABC);
    // вывод certutil -hashfile
    let cu = format!("SHA256 hash of {z}:\r\n{ABC}\r\nCertUtil: -hashfile command completed successfully.\r\n");
    assert_eq!(updater::parse_sha256_file(&cu, z).unwrap(), ABC);
    assert!(updater::parse_sha256_file(&format!("{ABC}  other.zip"), z).is_err());
    assert!(updater::parse_sha256_file("deadbeef  x.zip", z).is_err());
    assert!(updater::parse_sha256_file("", z).is_err());
}

#[test]
fn checksum_verify() {
    assert_eq!(updater::sha256_hex(b"abc"), ABC);
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("a.zip");
    fs::write(&f, b"abc").unwrap();
    assert_eq!(updater::sha256_file(&f).unwrap(), ABC);
    assert!(updater::verify_sha256(&f, ABC).is_ok());
    assert!(updater::verify_sha256(&f, &ABC.to_uppercase()).is_ok());
    assert!(updater::verify_sha256(&f, &ABC.replace('b', "c")).is_err());
}

// ------------------------------------------------------------ распаковка

#[test]
fn safe_paths() {
    let ok = |s: &str, want: &str| assert_eq!(updater::safe_rel_path(s), Some(PathBuf::from(want)), "{s}");
    ok("SvinoPonos-2.1.0/svinoponos.exe", "SvinoPonos-2.1.0/svinoponos.exe");
    ok("SvinoPonos-2.1.0\\models\\a.onnx", "SvinoPonos-2.1.0/models/a.onnx");
    ok("./a/./b.txt", "a/b.txt");
    for bad in ["../evil.txt", "a/../../evil.txt", "a\\..\\..\\evil.txt", "/etc/passwd", "\\\\server\\share\\x", "C:/Windows/x.dll",
                "C:evil.txt", "", "./", "a/.."] {
        assert_eq!(updater::safe_rel_path(bad), None, "{bad}");
    }
}

fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let f = fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (name, data) in entries {
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn extract_drops_dangerous_paths() {
    let d = tempfile::tempdir().unwrap();
    let zp = d.path().join("rel.zip");
    make_zip(&zp, &[
        ("SvinoPonos-2.1.0/svinoponos.exe", b"new exe"),
        ("SvinoPonos-2.1.0/models/det.onnx", b"new model"),
        ("SvinoPonos-2.1.0/data/config.json", b"{}"),
        ("../evil.txt", b"x"),
        ("SvinoPonos-2.1.0/../../evil2.txt", b"x"),
        ("/abs.txt", b"x"),
        ("C:/win.txt", b"x"),
        ("SvinoPonos-2.1.0\\README.txt", b"readme"),
    ]);
    let out = d.path().join("unpacked");
    let ex = updater::extract_zip(&zp, &out).unwrap();
    assert_eq!(ex.skipped.len(), 4, "{:?}", ex.skipped);
    assert!(!d.path().join("evil.txt").exists());
    assert!(!d.path().join("evil2.txt").exists());
    assert_eq!(fs::read(out.join("SvinoPonos-2.1.0/models/det.onnx")).unwrap(), b"new model");
    assert_eq!(fs::read(out.join("SvinoPonos-2.1.0/README.txt")).unwrap(), b"readme");

    let (root, files) = updater::find_root(&ex.files).unwrap();
    assert_eq!(root, PathBuf::from("SvinoPonos-2.1.0"));
    let mut inst = updater::files_to_install(&files);
    inst.sort();
    assert_eq!(inst, vec![PathBuf::from("README.txt"), PathBuf::from("models/det.onnx"), PathBuf::from("svinoponos.exe")]);
}

#[test]
fn extract_rejects_broken_archive() {
    let d = tempfile::tempdir().unwrap();
    let zp = d.path().join("bad.zip");
    fs::write(&zp, b"PK not really a zip").unwrap();
    assert!(updater::extract_zip(&zp, &d.path().join("u")).is_err());
    assert!(updater::find_root(&[PathBuf::from("a/readme.txt")]).is_none());
}

#[test]
fn protected_folders_are_skipped() {
    let files: Vec<PathBuf> = ["svinoponos.exe", "data/config.json", "Data/map/0_0.webp", "profiles/1.json", "update/x", "models/a.onnx",
                               "x.dll.old", "data"]
        .iter().map(PathBuf::from).collect();
    let got = updater::files_to_install(&files);
    assert_eq!(got, vec![PathBuf::from("svinoponos.exe"), PathBuf::from("models/a.onnx"), PathBuf::from("data")]);
}

// ------------------------------------------------------------ замена и откат

/// Папка программы: exe, dll, модели (одна своя), данные пользователя.
fn program(dir: &Path) {
    fs::create_dir_all(dir.join("models")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("svinoponos.exe"), b"old exe").unwrap();
    fs::write(dir.join("onnxruntime.dll"), b"old dll").unwrap();
    fs::write(dir.join("models/det.onnx"), b"old model").unwrap();
    fs::write(dir.join("models/my_own.onnx"), b"user model").unwrap();
    fs::write(dir.join("data/config.json"), b"user config").unwrap();
}

/// Новая версия: exe, dll, модель, новый файл в новой папке.
fn release(dir: &Path) -> Vec<PathBuf> {
    fs::create_dir_all(dir.join("models")).unwrap();
    fs::create_dir_all(dir.join("extra/sub")).unwrap();
    fs::write(dir.join("svinoponos.exe"), b"new exe").unwrap();
    fs::write(dir.join("onnxruntime.dll"), b"new dll").unwrap();
    fs::write(dir.join("models/det.onnx"), b"new model").unwrap();
    fs::write(dir.join("extra/sub/notes.txt"), b"notes").unwrap();
    ["svinoponos.exe", "onnxruntime.dll", "models/det.onnx", "extra/sub/notes.txt"].iter().map(PathBuf::from).collect()
}

#[test]
fn install_replaces_and_cleanup_removes_old() {
    let t = tempfile::tempdir().unwrap();
    let prog = t.path().join("prog");
    let src = t.path().join("prog/update/unpacked/SvinoPonos-2.1.0");
    program(&prog);
    let files = release(&src);
    let olds = updater::install(&src, &prog, &files).unwrap();
    assert_eq!(olds.len(), 3);
    assert_eq!(fs::read(prog.join("svinoponos.exe")).unwrap(), b"new exe");
    assert_eq!(fs::read(prog.join("svinoponos.exe.old")).unwrap(), b"old exe");
    assert_eq!(fs::read(prog.join("models/det.onnx")).unwrap(), b"new model");
    assert_eq!(fs::read(prog.join("models/my_own.onnx")).unwrap(), b"user model");
    assert_eq!(fs::read(prog.join("data/config.json")).unwrap(), b"user config");
    assert_eq!(fs::read(prog.join("extra/sub/notes.txt")).unwrap(), b"notes");

    updater::write_old_list(&prog.join(updater::UPDATE_DIR), &olds).unwrap();
    // чужой *.old рядом не трогаем: удаляются только файлы из списка
    fs::write(prog.join("someone.old"), b"keep").unwrap();
    assert_eq!(updater::cleanup(&prog), 0);
    assert!(!prog.join("svinoponos.exe.old").exists());
    assert!(!prog.join("onnxruntime.dll.old").exists());
    assert!(!prog.join("models/det.onnx.old").exists());
    assert!(!prog.join(updater::UPDATE_DIR).exists());
    assert!(prog.join("someone.old").exists());
    assert_eq!(fs::read(prog.join("data/config.json")).unwrap(), b"user config");
}

#[test]
fn install_twice_overwrites_stale_old() {
    let t = tempfile::tempdir().unwrap();
    let prog = t.path().join("prog");
    let src = t.path().join("src");
    program(&prog);
    fs::write(prog.join("svinoponos.exe.old"), b"stale").unwrap();
    let files = release(&src);
    updater::install(&src, &prog, &files).unwrap();
    assert_eq!(fs::read(prog.join("svinoponos.exe.old")).unwrap(), b"old exe");
}

#[test]
fn install_failure_rolls_back() {
    let t = tempfile::tempdir().unwrap();
    let prog = t.path().join("prog");
    let src = t.path().join("src");
    program(&prog);
    let mut files = release(&src);
    // новый файл в новой папке — до сбоя, чтобы проверить, что папка тоже убирается
    files.rotate_right(1);
    let mut n = 0;
    let err = updater::install_with(&src, &prog, &files, |a, b| {
        n += 1;
        if n == 4 {
            return Err(std::io::Error::other("диск полон"));
        }
        fs::copy(a, b).map(|_| ())
    }).unwrap_err();
    assert!(err.contains("диск полон"), "{err}");
    assert_eq!(fs::read(prog.join("svinoponos.exe")).unwrap(), b"old exe");
    assert_eq!(fs::read(prog.join("onnxruntime.dll")).unwrap(), b"old dll");
    assert_eq!(fs::read(prog.join("models/det.onnx")).unwrap(), b"old model");
    assert_eq!(fs::read(prog.join("models/my_own.onnx")).unwrap(), b"user model");
    assert_eq!(fs::read(prog.join("data/config.json")).unwrap(), b"user config");
    assert!(!prog.join("extra").exists());
    for f in ["svinoponos.exe.old", "onnxruntime.dll.old", "models/det.onnx.old"] {
        assert!(!prog.join(f).exists(), "{f}");
    }
}

#[test]
fn cleanup_without_update_is_noop() {
    let t = tempfile::tempdir().unwrap();
    program(t.path());
    assert_eq!(updater::cleanup(t.path()), 0);
    assert!(t.path().join("svinoponos.exe").exists());
    // остаток прошлого запуска без списка — exe.old удаляется всегда
    fs::write(t.path().join("svinoponos.exe.old"), b"x").unwrap();
    assert_eq!(updater::cleanup(t.path()), 0);
    assert!(!t.path().join("svinoponos.exe.old").exists());
}
