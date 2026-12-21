@echo off
rem Computer Launcher: builds once if needed, then starts. "start.bat rebuild" forces a new build.
cd /d "%~dp0"
set EXE=src-tauri\target\release\computer-launcher.exe
if /i "%1"=="rebuild" goto build
if exist "%EXE%" goto run
:build
where cargo >nul 2>nul || (echo Rust manque : installe-le depuis https://rustup.rs & pause & exit /b 1)
where npm >nul 2>nul || (echo Node.js manque : installe-le depuis https://nodejs.org & pause & exit /b 1)
if not exist node_modules call npm install --no-fund --no-audit || (pause & exit /b 1)
echo Construction du launcher (quelques minutes la premiere fois)...
call npx tauri build --no-bundle || (pause & exit /b 1)
:run
start "" "%EXE%"
