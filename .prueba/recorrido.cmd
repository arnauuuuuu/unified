@echo off
chcp 65001 > nul
set CODEX_NON_INTERACTIVE=1
set RESULTADOS=C:\p\r
if exist C:\p\opciones.cmd call C:\p\opciones.cmd
echo %TIME% --- programas de las IA, como los instala cualquiera
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://claude.ai/install.ps1 | iex" > %RESULTADOS%\programas.txt 2>&1
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://chatgpt.com/codex/install.ps1 | iex" >> %RESULTADOS%\programas.txt 2>&1
echo %TIME% --- instalador de Unified, sin permisos de administrador
start /wait "" C:\p\instalador.exe /S
echo codigo %ERRORLEVEL%
dir /b "%LOCALAPPDATA%\Unified" "%APPDATA%\Microsoft\Windows\Start Menu\Programs"
reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Unified
echo %TIME% --- recorrido
set UNIFIED_EXE=%LOCALAPPDATA%\Unified\unified.exe
if defined ESCRITORIO start "" %SystemRoot%\explorer.exe
if defined ESCRITORIO ping -n 13 127.0.0.1 > nul
if defined ESCRITORIO powershell -NoProfile -ExecutionPolicy Bypass -File C:\p\prueba\escritorio.ps1
node C:\p\prueba\windows.js > %RESULTADOS%\recorrido.txt 2>&1
type %RESULTADOS%\recorrido.txt
echo %TIME% --- desinstalador
start /wait "" "%LOCALAPPDATA%\Unified\uninstall.exe" /S
ping -n 6 127.0.0.1 > nul
dir /b "%LOCALAPPDATA%\Unified" "%USERPROFILE%\.unified" 2>&1
echo %TIME% fin
