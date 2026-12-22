# La misma llamada que hace Unified para abrir una carpeta, hecha por el usuario que se ejecuta.
$d = "C:\p\Mi tienda $([char]0xF1)"; New-Item -ItemType Directory -Force $d | Out-Null
Add-Type -Namespace W -Name S -MemberDefinition '[DllImport("shell32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr ILCreateFromPathW(string p); [DllImport("shell32.dll")] public static extern int SHOpenFolderAndSelectItems(IntPtr f, uint n, IntPtr[] a, uint g); [DllImport("ole32.dll")] public static extern int CoInitialize(IntPtr r);'
$null = [W.S]::CoInitialize([IntPtr]::Zero); $i = [W.S]::ILCreateFromPathW($d)
"$(whoami) abre ${d}: 0x$([W.S]::SHOpenFolderAndSelectItems($i, 1, @($i), 0).ToString('X'))"; Start-Sleep 4
try { (New-Object -ComObject Shell.Application).Windows() | ForEach-Object { "a la vista: $($_.Document.Folder.Self.Path)" } } catch { "el Explorador no responde: $($_.Exception.Message)" }
