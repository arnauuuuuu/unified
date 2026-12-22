# Crea un usuario corriente, sin permisos de administrador, y ejecuta un guion como él.
# uso: persona.ps1 guion.cmd [minutos]
param([string]$Guion, [int]$Minutos = 5)
$C = 'C:\p'; New-Item -ItemType Directory -Force $C | Out-Null
$clave = 'Px!' + [guid]::NewGuid().ToString('N').Substring(0, 14)
if (Get-LocalUser persona -ErrorAction SilentlyContinue) { Set-LocalUser persona -Password (ConvertTo-SecureString $clave -AsPlainText -Force) }
else { New-LocalUser persona -Password (ConvertTo-SecureString $clave -AsPlainText -Force) | Out-Null; Add-LocalGroupMember -Group Users -Member persona }
icacls $C /grant 'persona:(OI)(CI)F' | Out-Null
$cred = New-Object Management.Automation.PSCredential('persona', (ConvertTo-SecureString $clave -AsPlainText -Force))
Remove-Item "$C\fin.txt" -ErrorAction SilentlyContinue
Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d', '/c', "`"$Guion > $C\salida.txt 2>&1 & echo listo> $C\fin.txt`"" -Credential $cred -LoadUserProfile -WorkingDirectory $C -WindowStyle Hidden
$fin = (Get-Date).AddMinutes($Minutos)
while (-not (Test-Path "$C\fin.txt") -and (Get-Date) -lt $fin) { Start-Sleep -Milliseconds 300 }
Get-Content "$C\salida.txt" -Encoding UTF8
if (-not (Test-Path "$C\fin.txt")) { 'SE HA AGOTADO EL TIEMPO'; exit 1 }
