@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"
echo === Сборка SvinoPonos.exe ===

rem 1. Python 3.12 или 3.11 (64-бит). Сначала через лаунчер py, потом python из PATH.
set "PY="
for %%V in (3.12 3.11) do (
  if not defined PY (
    py -%%V -c "import struct,sys; sys.exit(0 if struct.calcsize('P')==8 else 1)" >nul 2>&1 && set "PY=py -%%V"
  )
)
if not defined PY (
  python -c "import struct,sys; sys.exit(0 if struct.calcsize('P')==8 and (3,10)<=sys.version_info[:2]<(3,13) else 1)" >nul 2>&1 && set "PY=python"
)
if not defined PY (
  if exist "%LOCALAPPDATA%\Programs\Python\Python312\python.exe" set "PY=%LOCALAPPDATA%\Programs\Python\Python312\python.exe"
)
if not defined PY (
  echo Python не найден. Ставлю Python 3.12 для текущего пользователя через winget...
  winget install -e --id Python.Python.3.12 --source winget --scope user --silent --accept-package-agreements --accept-source-agreements
  if exist "%LOCALAPPDATA%\Programs\Python\Python312\python.exe" set "PY=%LOCALAPPDATA%\Programs\Python\Python312\python.exe"
)
if not defined PY (
  echo Не удалось найти или установить 64-битный Python 3.11/3.12.
  echo Установите его с python.org и запустите build.bat ещё раз.
  goto :err
)
echo Python: %PY%
if not "%PY:~0,3%"=="py " set "PY="%PY%""

rem 2. Отдельное окружение, чтобы не трогать системный Python
if not exist ".venv\Scripts\python.exe" (
  %PY% -m venv .venv || goto :err
)
set "VPY=.venv\Scripts\python.exe"
"%VPY%" -m pip install --upgrade pip >nul
"%VPY%" -m pip install -r requirements.txt pyinstaller || goto :err

rem 3. Проверки
"%VPY%" tests\test_core.py || goto :err

rem 4. Сборка
"%VPY%" -m PyInstaller --noconfirm SvinoPonos.spec || goto :err

rem 5. Самопроверка собранного файла (без окна, результат в selftest.txt)
set "ST_SHOT="
if exist "docs\test_screenshot.png" set "ST_SHOT=docs\test_screenshot.png"
start "" /wait "dist\SvinoPonos.exe" --selftest %ST_SHOT%
echo.
echo --- самопроверка ---
type "%LOCALAPPDATA%\SvinoPonos\selftest.txt"
echo.
echo.
echo Готово: %CD%\dist\SvinoPonos.exe
echo Этот один файл можно копировать на любой компьютер с Windows 10/11 64-бит.
pause
exit /b 0

:err
echo.
echo Сборка остановлена из-за ошибки (см. выше).
pause
exit /b 1
