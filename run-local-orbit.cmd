@echo off
setlocal

set "PROJECT_ROOT=%~dp0"
set "TAURI_ROOT=%PROJECT_ROOT%src-tauri"
set "BUILD_DIR=%TAURI_ROOT%\target-user-build-v2"
set "APP_PATH=%BUILD_DIR%\release\local-orbit.exe"

pushd "%TAURI_ROOT%"
cargo tauri build --no-bundle --config tauri.dev.conf.json -- --target-dir "%BUILD_DIR%"
set "BUILD_EXIT=%ERRORLEVEL%"
popd

if not "%BUILD_EXIT%"=="0" (
  echo Local Orbit build failed with exit code %BUILD_EXIT%.
  echo Close any Local Orbit Dev window before rebuilding.
  pause
  exit /b %BUILD_EXIT%
)

if not exist "%APP_PATH%" (
  echo Build succeeded but the executable was not found at "%APP_PATH%".
  pause
  exit /b 1
)

powershell.exe -NoProfile -Command "Start-Process -FilePath '%APP_PATH%' -WorkingDirectory '%BUILD_DIR%\release' -ErrorAction Stop"
if errorlevel 1 (
  echo Local Orbit Dev could not be launched.
  pause
  exit /b 1
)
endlocal
