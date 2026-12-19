@echo off
rem Runs HYUUMANOIDO as a desktop app in development mode (live reload).
rem First run: installs npm packages and builds the base mesh asset pack.
setlocal
cd /d "%~dp0"
call :prereqs || goto :fail

rem Builds the asset pack on first run, and again whenever its format changes.
echo [HYUUMANOIDO] Checking the base mesh asset pack - the first build downloads about 410 MB...
cargo run --release -p import-makehuman -- --fetch --if-stale || goto :fail

if not exist "app\node_modules" (
    echo [HYUUMANOIDO] Installing npm packages...
    pushd app
    call npm install || (popd & goto :fail)
    popd
)

echo [HYUUMANOIDO] Starting the desktop app...
pushd app
call npm run tauri dev
set "CODE=%ERRORLEVEL%"
popd
if not "%CODE%"=="0" goto :fail
exit /b 0

:prereqs
if exist "%USERPROFILE%\.cargo\bin\cargo.exe" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul || (echo [HYUUMANOIDO] Rust is not installed: https://rustup.rs & exit /b 1)
where npm >nul 2>nul || (echo [HYUUMANOIDO] Node.js is not installed: https://nodejs.org & exit /b 1)
where git >nul 2>nul || (echo [HYUUMANOIDO] git is not installed: https://git-scm.com & exit /b 1)
where wasm-pack >nul 2>nul || (
    echo [HYUUMANOIDO] Installing wasm-pack...
    cargo install wasm-pack --locked || exit /b 1
)
rustup target list --installed | findstr /c:"wasm32-unknown-unknown" >nul || rustup target add wasm32-unknown-unknown || exit /b 1
exit /b 0

:fail
echo.
echo [HYUUMANOIDO] Something went wrong; see the messages above.
pause
exit /b 1
