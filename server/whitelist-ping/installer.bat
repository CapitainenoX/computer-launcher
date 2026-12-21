@echo off
rem Installs the whitelist plugin on the Computer SMP machine through the SMP admin script.
rem You type the sudo password yourself; it is never stored.
cd /d "%~dp0"
set ADMIN=%USERPROFILE%\Desktop\Computeur SMP\scripts\administrer_pelican.py
if not exist "%ADMIN%" (echo Script introuvable : %ADMIN% & pause & exit /b 1)
if not exist "target\LauncherWhitelistPing-1.0.0.jar" (echo Jar introuvable : lance "mvn package" d'abord. & pause & exit /b 1)
python "%ADMIN%" install.sh --payload-file target\LauncherWhitelistPing-1.0.0.jar
pause
