@echo off
chcp 65001 >nul
rem Сборка и проверка Rust-версии. Итог пишется в rust_build_log.txt рядом с этим файлом.
setlocal
set "ROOT=%~dp0"
set "LOG=%ROOT%rust_build_log.txt"
set "BIN=%ROOT%rust_bin"
rem onnxruntime.dll: rust\ort\ (положите из архива релиза) или уже лежащий в rust_bin
set "ORTSRC=%ROOT%rust\ort"
cd /d "%ROOT%rust"
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
echo SvinoPonos RUST: сборка %date% %time% > "%LOG%"
where cargo >nul 2>nul
if errorlevel 1 (
  echo [FAIL] Rust не найден. Установите: winget install -e --id Rustlang.Rustup >> "%LOG%"
  goto :end
)
cargo --version >> "%LOG%" 2>&1
echo ---- сборка >> "%LOG%"
rem пути к исходникам в exe — без имени пользователя (для публичного релиза)
set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~"
cargo build --release >> "%LOG%" 2>&1
if errorlevel 1 (
  echo [FAIL] сборка не прошла >> "%LOG%"
  goto :end
)
if not exist "%BIN%" mkdir "%BIN%"
if not exist "%BIN%\models" mkdir "%BIN%\models"
copy /y "target\release\svinoponos-core.exe" "%BIN%\" >nul
copy /y "target\release\svinoponos-ocr.exe" "%BIN%\" >nul
copy /y "target\release\svinoponos-probe.exe" "%BIN%\" >nul
copy /y "target\release\svinoponos-locate.exe" "%BIN%\" >nul
copy /y "target\release\svinoponos-live.exe" "%BIN%\" >nul
copy /y "target\release\svinoponos.exe" "%BIN%\" >nul
copy /y "models\*.onnx" "%BIN%\models\" >nul
if exist "%ORTSRC%\onnxruntime.dll" (
  copy /y "%ORTSRC%\onnxruntime.dll" "%BIN%\" >nul
  if exist "%ORTSRC%\onnxruntime_providers_shared.dll" copy /y "%ORTSRC%\onnxruntime_providers_shared.dll" "%BIN%\" >nul
) else if not exist "%BIN%\onnxruntime.dll" (
  echo [--] onnxruntime.dll нет ни в rust\ort, ни в rust_bin: распознавание не заработает >> "%LOG%"
)
set "SVINOPONOS_ORT=%BIN%\onnxruntime.dll"
set "SVINOPONOS_MODELS=%BIN%\models"
echo ---- тесты >> "%LOG%"
cargo test --release >> "%LOG%" 2>&1
if errorlevel 1 echo [FAIL] тесты не прошли >> "%LOG%"
cd /d "%ROOT%"
if exist "%ROOT%rust_ui_shot.png" del "%ROOT%rust_ui_shot.png"
echo ---- проверка на базе точек >> "%LOG%"
"%BIN%\svinoponos-core.exe" plan rust\data\bundled\markers_merged.csv 0.3 >> "%LOG%" 2>&1
echo ---- распознавание по скриншоту >> "%LOG%"
"%BIN%\svinoponos-ocr.exe" docs\test_screenshot.png rust\tests\data\reward_strip.png 1 >> "%LOG%" 2>&1
"%BIN%\svinoponos-ocr.exe" docs\test_screenshot.png rust\tests\data\reward_strip.png 2 >> "%LOG%" 2>&1
echo ---- позиция по мини-карте >> "%LOG%"
"%BIN%\svinoponos-locate.exe" rust\data\bundled\map docs\test_screenshot.png docs\screens\1.png docs\screens\2.png docs\screens\3.png docs\screens\4.png docs\screens\5.png >> "%LOG%" 2>&1
echo ---- Windows: захват, окно, клавиши >> "%LOG%"
"%BIN%\svinoponos-probe.exe" >> "%LOG%" 2>&1
echo ---- окно: снимок в rust_ui_shot.png >> "%LOG%"
"%BIN%\svinoponos.exe" --screenshot "%ROOT%rust_ui_shot.png" --size 1600x940 >> "%LOG%" 2>&1
if exist "%ROOT%rust_ui_shot.png" (echo [OK]   снимок окна готов >> "%LOG%") else (echo [FAIL] снимок окна не получился >> "%LOG%")
echo ---- упаковка релиза >> "%LOG%"
rem архив для GitHub Releases: dist\SvinoPonos-<версия>-windows-x64.zip и рядом .sha256 —
rem файл суммы обязательно прикладывать к релизу: без него программа не поставит обновление
set "VER="
for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version = " "%ROOT%rust\Cargo.toml"') do if not defined VER set "VER=%%~v"
set "PKG=SvinoPonos-%VER%"
set "DIST=%ROOT%dist"
set "ZIPNAME=%PKG%-windows-x64.zip"
if exist "%DIST%\%PKG%" rmdir /s /q "%DIST%\%PKG%"
mkdir "%DIST%\%PKG%\models"
copy /y "%BIN%\svinoponos.exe" "%DIST%\%PKG%\" >nul
copy /y "%BIN%\onnxruntime*.dll" "%DIST%\%PKG%\" >nul
copy /y "%BIN%\models\*.onnx" "%DIST%\%PKG%\models\" >nul
copy /y "%ROOT%LICENSE" "%DIST%\%PKG%\LICENSE.txt" >nul
rem README.txt, THIRD-PARTY-NOTICES.txt и лицензии компонентов, если лежат в rust\release
if exist "%ROOT%rust\release\*.txt" copy /y "%ROOT%rust\release\*.txt" "%DIST%\%PKG%\" >nul
if exist "%DIST%\%ZIPNAME%" del "%DIST%\%ZIPNAME%"
if exist "%DIST%\%ZIPNAME%.sha256" del "%DIST%\%ZIPNAME%.sha256"
tar -a -c -f "%DIST%\%ZIPNAME%" -C "%DIST%" "%PKG%" >> "%LOG%" 2>&1
if errorlevel 1 (
  echo [FAIL] архив не собран: нужен tar.exe из Windows 10 1803 или новее >> "%LOG%"
  goto :end
)
powershell -NoProfile -ExecutionPolicy Bypass -Command "$z='%DIST%\%ZIPNAME%'; $h=(Get-FileHash -Algorithm SHA256 -LiteralPath $z).Hash.ToLower(); [IO.File]::WriteAllText($z+'.sha256', $h+'  %ZIPNAME%'+[char]10)" >> "%LOG%" 2>&1
if exist "%DIST%\%ZIPNAME%.sha256" (
  echo [OK]   архив: dist\%ZIPNAME% и dist\%ZIPNAME%.sha256 — приложите оба к релизу >> "%LOG%"
) else (
  echo [FAIL] файл суммы не создан: без него обновление из программы не встанет >> "%LOG%"
)
echo [OK] готово >> "%LOG%"
:end
endlocal
