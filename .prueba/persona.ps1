# Crea un usuario corriente, sin permisos de administrador, y ejecuta un guion como el. Sin acentos, que PowerShell 5 no los lee bien sin BOM.
# uso: persona.ps1 guion.cmd [minutos] [-SinEsperar]      deja C:\p\salida-guion.txt y, al acabar, C:\p\fin-guion.txt
param([string]$Guion, [int]$Minutos = 5, [switch]$SinEsperar)
$C = 'C:\p'; New-Item -ItemType Directory -Force $C, "$C\r" | Out-Null
$n = [IO.Path]::GetFileNameWithoutExtension($Guion); $guardada = "$env:RUNNER_TEMP\persona.txt"
if (-not (Test-Path $guardada)) {
  $clave = 'Px!' + [guid]::NewGuid().ToString('N').Substring(0, 14); Set-Content $guardada $clave
  New-LocalUser persona -Password (ConvertTo-SecureString $clave -AsPlainText -Force) | Out-Null; Add-LocalGroupMember -Group Users -Member persona
}
icacls $C /grant 'persona:(OI)(CI)F' | Out-Null
$cred = New-Object Management.Automation.PSCredential('persona', (ConvertTo-SecureString (Get-Content $guardada) -AsPlainText -Force))
Remove-Item "$C\fin-$n.txt" -ErrorAction SilentlyContinue
Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d', '/c', "`"$Guion > $C\salida-$n.txt 2>&1 & echo listo> $C\fin-$n.txt`"" -Credential $cred -LoadUserProfile -WorkingDirectory $C -WindowStyle Hidden
if ($SinEsperar) { "$n en marcha"; exit 0 }
$fin = (Get-Date).AddMinutes($Minutos)
while (-not (Test-Path "$C\fin-$n.txt") -and (Get-Date) -lt $fin) { Start-Sleep -Milliseconds 300 }
Get-Content "$C\salida-$n.txt" -Encoding UTF8
if (-not (Test-Path "$C\fin-$n.txt")) { 'SE HA AGOTADO EL TIEMPO'; exit 1 }
if (Select-String -Path "$C\salida-$n.txt" -Pattern 'con fallos' -Quiet) { exit 1 }
