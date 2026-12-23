# Con otra ventana maximizada detras, se pulsa Actualizar con el raton: al volver a abrirse, Unified tiene que quedar delante.
# Sin acentos, que PowerShell 5 no los lee bien sin BOM. uso: delante.ps1 direccion
param([string]$Direccion)
$R = 'C:\p\r'; $exe = "$env:LOCALAPPDATA\Unified\unified.exe"; $malas = 0; $t0 = Get-Date
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Threading;
public static class V {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  public static void Clic(int x, int y) { SetCursorPos(x, y); Thread.Sleep(150); mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
}
'@
function Di($m) { '{0,6:n1} s  {1}' -f ((Get-Date) - $t0).TotalSeconds, $m }
function Bien($c, $m) { if (-not $c) { $script:malas++ }; Di ("$(if ($c) { 'bien' } else { 'MAL ' })  $m") }
function Foto($n) { $b = [Windows.Forms.SystemInformation]::VirtualScreen; $m = New-Object Drawing.Bitmap $b.Width, $b.Height; [Drawing.Graphics]::FromImage($m).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size); $m.Save("$R\$n.png"); $m.Dispose() }
function Delante { $p = [uint32]0; $null = [V]::GetWindowThreadProcessId([V]::GetForegroundWindow(), [ref]$p); $q = Get-Process -Id $p -ErrorAction SilentlyContinue; "$($q.ProcessName) [$($q.MainWindowTitle)]" }
function Mias { @(Get-Process unified -ErrorAction SilentlyContinue | ForEach-Object Id) }
function Boton($nombre) {
  $c = New-Object Windows.Automation.AndCondition (New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $nombre), (New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::Button))
  $e = [Windows.Automation.AutomationElement]::RootElement.FindFirst([Windows.Automation.TreeScope]::Descendants, $c); if ($e) { $e.Current.BoundingRectangle }
}
Start-Process C:\p\0.3.99.exe /S -Wait; Di "instalada: $((Get-Item $exe).VersionInfo.ProductVersion) - $(whoami)"
$datos = 'C:\p\datos-delante'; $proyecto = 'C:\p\proyecto-delante'; New-Item -ItemType Directory -Force $datos, $proyecto | Out-Null; Set-Content "$proyecto\hola.txt" hola
@{ last_project = $proyecto } | ConvertTo-Json | Set-Content -Encoding ascii "$datos\ajustes.json"
$otra = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'Otra ventana'; `$f.WindowState = 'Maximized'; `$f.BackColor = 'SteelBlue'; [Windows.Forms.Application]::Run(`$f)"
Start-Sleep 4; [V]::Clic(500, 400); Start-Sleep 1; Di "antes de abrir, delante: $(Delante)"
$env:UNIFIED_HOME = $datos; $env:UNIFIED_UPDATES = $Direccion; Start-Process $exe; Start-Sleep 9; Di "abierta, delante: $(Delante)"; Foto d1-aviso
$vieja = (Mias)[0]; $donde = $null; for ($i = 0; $i -lt 15 -and -not $donde; $i++) { $donde = Boton 'Actualizar'; if (-not $donde) { Start-Sleep -Milliseconds 500 } }
if ($donde) { $x = [int]($donde.X + $donde.Width / 2); $y = [int]($donde.Y + $donde.Height / 2); Di "el boton, en $x,$y" } else { $x = 677; $y = 580; Di "no encuentro el boton: pulso en $x,$y" }
$t = Get-Date; [V]::Clic($x, $y); $antes = ''; $n = 0; $nueva = $null
while (((Get-Date) - $t).TotalSeconds -lt 60) {
  $ahora = "delante: $(Delante) - abiertas: $((Get-Process -Name unified, 'Unified-*' -ErrorAction SilentlyContinue | ForEach-Object { "$($_.ProcessName) $($_.Id)" }) -join ', ')"
  if ($ahora -ne $antes) { Di $ahora; $antes = $ahora; if ($n -lt 14) { Foto ('d2-{0:d2}' -f $n); $n++ } }
  $nueva = @(Mias | Where-Object { $_ -ne $vieja })[0]; if ($nueva) { break }; Start-Sleep -Milliseconds 120
}
Bien ([bool]$nueva) ('se vuelve a abrir sola: {0:n1} s' -f ((Get-Date) - $t).TotalSeconds)
foreach ($i in 1..5) { Start-Sleep 1; $ahora = "delante: $(Delante)"; if ($ahora -ne $antes) { Di $ahora; $antes = $ahora } }
Foto d3-al-final; Bien ((Delante) -like 'unified *') "la nueva queda delante: $(Delante)"; Bien ((Get-Item $exe).VersionInfo.ProductVersion -eq '0.4.0') 'es la 0.4.0'
Mias | ForEach-Object { Stop-Process -Id $_ -Force }; Stop-Process -Id $otra.Id -Force; Start-Sleep 2; Start-Process "$env:LOCALAPPDATA\Unified\uninstall.exe" /S -Wait
if ($malas) { "con fallos: $malas"; exit 1 }; 'todo bien'; exit 0
