@echo off
rem Ricompila koli studio. Serve koli nel PATH; prima chiudi l'app.
cd /d "%~dp0"
koli build main.koli -o koli-studio.exe
if errorlevel 1 goto errore
koli run vesti.koli -- koli-studio.exe
if errorlevel 1 goto errore
exit /b 0

:errore
pause
exit /b 1
