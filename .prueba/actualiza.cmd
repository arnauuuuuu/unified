@echo off
chcp 65001 > nul
set RESULTADOS=C:\p\r
call C:\p\direcciones.cmd
start /wait "" C:\p\0.3.99.exe /S
echo codigo %ERRORLEVEL%
node C:\p\prueba\actualiza-win.js %BIEN% %TOCADA% > C:\p\r\actualiza.txt 2>&1
type C:\p\r\actualiza.txt
start /wait "" "%LOCALAPPDATA%\Unified\uninstall.exe" /S
