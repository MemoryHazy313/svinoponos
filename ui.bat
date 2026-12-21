@echo off
chcp 65001 >nul
rem Окно SvinoPonos на Rust (собирается build_rust.bat).
set "ROOT=%~dp0"
set "BIN=%ROOT%rust_bin"
set "SVINOPONOS_ORT=%BIN%\onnxruntime.dll"
set "SVINOPONOS_MODELS=%BIN%\models"
cd /d "%ROOT%"
start "" "%BIN%\svinoponos.exe" %*
