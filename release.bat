@echo off
rem Builds the signed installer + latest.json for a GitHub release. Needs the private key in %USERPROFILE%\.tauri (never share it).
cd /d "%~dp0"
set TAURI_SIGNING_PRIVATE_KEY_PATH=%USERPROFILE%\.tauri\computer-launcher.key
set TAURI_SIGNING_PRIVATE_KEY_PASSWORD=
if not exist "%TAURI_SIGNING_PRIVATE_KEY_PATH%" (echo Cle privee introuvable. & pause & exit /b 1)
if not exist node_modules call npm install --no-fund --no-audit
call npx tauri build || (pause & exit /b 1)
node tools\latest-json.mjs || (pause & exit /b 1)
echo.
echo Fichiers a mettre dans la release GitHub : release\
explorer release
