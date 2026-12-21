@echo off
chcp 65001 >nul
rem Проверка Rust-версии в игре: читает экран и пишет, что увидела. Профиль не меняет.
rem Чтобы отметки писались в профиль, запустите: live.bat --write  (Python-версию тогда закройте).
title SvinoPonos RUST - проверка в игре
set "BIN=%~dp0rust_bin"
set "SVINOPONOS_ORT=%BIN%\onnxruntime.dll"
set "SVINOPONOS_MODELS=%BIN%\models"
cd /d "%~dp0"
"%BIN%\svinoponos-live.exe" %*
pause
