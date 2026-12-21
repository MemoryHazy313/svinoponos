//! Сборочный шаг: значок exe для Windows (assets/icon.ico в ресурсы файла).
//! На других системах ничего не делает. Если компилятора ресурсов нет (rc.exe / windres),
//! сборка не падает: exe просто будет без значка в проводнике (значок окна ставится в коде).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let result = std::panic::catch_unwind(|| {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", concat!("SvinoPonos ", env!("CARGO_PKG_VERSION")));
        res.set("FileDescription", "SvinoPonos - navigator for Silver Palace");
        res.set("CompanyName", "SvinoPonos contributors");
        res.set("LegalCopyright", "MIT License, SvinoPonos contributors");
        res.compile()
    });
    match result {
        Ok(Ok(())) => {}
        Ok(Err(e)) => println!("cargo:warning=значок exe не встроен (нет компилятора ресурсов?): {e}"),
        Err(_) => println!("cargo:warning=значок exe не встроен: сбой winresource"),
    }
}
