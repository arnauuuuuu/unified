@echo off
chcp 65001 > nul
whoami
whoami /groups | findstr /i "Label Admin"
echo PATH=%PATH%
where node python git bash
node --version
python --version
git --version
echo %TIME% instalo claude
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://claude.ai/install.ps1 | iex"
echo %TIME% instalo codex
set CODEX_NON_INTERACTIVE=1
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://chatgpt.com/codex/install.ps1 | iex"
echo %TIME% listos
"%USERPROFILE%\.local\bin\claude.exe" --version
"%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe" --version
reg query HKCU\Environment
start "" "%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe" --no-first-run --user-data-dir=C:\p\edge --remote-debugging-port=9555 https://example.com
ping -n 7 127.0.0.1 > nul
curl -s http://127.0.0.1:9555/json/version
tasklist /v /fi "IMAGENAME eq msedge.exe" | findstr /i persona
