# Dice de quien es el escritorio. Sin acentos, que PowerShell 5 no los lee bien sin BOM.
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetShellWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);'
[uint32]$p = 0; $null = [W.U]::GetWindowThreadProcessId([W.U]::GetShellWindow(), [ref]$p)
"escritorio: proceso $p $((Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName), visto por $(whoami)"
Get-CimInstance Win32_Process -Filter "Name='explorer.exe'" | ForEach-Object { "explorer $($_.ProcessId) de $((Invoke-CimMethod -InputObject $_ -MethodName GetOwner).User)" }
try { "ventanas del Explorador: $(@((New-Object -ComObject Shell.Application).Windows()).Count)" } catch { "el Explorador no responde: $($_.Exception.Message)" }
