@echo off
chcp 65001 > nul
set RESULTADOS=C:\p\r
if exist C:\p\opciones.cmd call C:\p\opciones.cmd
echo %TIME% --- espera a los programas de las IA
:espera
if exist C:\p\fin-programas.txt goto listos
ping -n 2 127.0.0.1 > nul
goto espera
:listos
type C:\p\salida-programas.txt
echo %TIME% --- instalador de Unified, sin permisos de administrador
start /wait "" C:\p\instalador.exe /S
echo codigo %ERRORLEVEL%
dir /b "%LOCALAPPDATA%\Unified" "%APPDATA%\Microsoft\Windows\Start Menu\Programs"
reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Unified
echo %TIME% --- recorrido
set UNIFIED_EXE=%LOCALAPPDATA%\Unified\unified.exe
node C:\p\prueba\windows.js > %RESULTADOS%\recorrido.txt 2>&1
type %RESULTADOS%\recorrido.txt
echo %TIME% --- desinstalador
start /wait "" "%LOCALAPPDATA%\Unified\uninstall.exe" /S
ping -n 6 127.0.0.1 > nul
dir /b "%LOCALAPPDATA%\Unified" "%USERPROFILE%\.unified" 2>&1
echo %TIME% fin
