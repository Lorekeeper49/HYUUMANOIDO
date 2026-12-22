@echo off
rem Builds HYUUMANOIDO installers for distribution (release build).
rem Output: target\release\bundle\  (msi\ and nsis\ installers on Windows)
setlocal
cd /d "%~dp0"
call :prereqs || goto :fail

rem Builds the asset pack on first run, and again whenever its format changes.
echo [HYUUMANOIDO] Checking the base mesh asset pack - the first build downloads about 410 MB...
cargo run --release -p import-makehuman -- --fetch --if-stale || goto :fail

echo [HYUUMANOIDO] Installing npm packages...
pushd app
call npm ci || call npm install || (popd & goto :fail)

echo [HYUUMANOIDO] Running tests...
popd
cargo test --workspace --quiet || goto :fail
rem How well pictures are read; too slow without optimisation.
cargo test --release -p hyuu-vision --features onnx --test accuracy --quiet || goto :fail

echo [HYUUMANOIDO] Building installers - this takes a few minutes...
pushd app
call npm run tauri build
set "CODE=%ERRORLEVEL%"
popd
if not "%CODE%"=="0" goto :fail

echo.
echo [HYUUMANOIDO] Done. Installers:
dir /s /b "target\release\bundle\*.msi" "target\release\bundle\*.exe" 2>nul
if not defined HYUU_NO_OPEN if exist "target\release\bundle" start "" "target\release\bundle"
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
echo [HYUUMANOIDO] Build failed; see the messages above.
pause
exit /b 1
