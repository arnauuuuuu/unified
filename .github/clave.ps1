# Crea la clave con la que se firman las versiones de Unified. Se hace una sola vez, en Windows:
#
#   irm https://raw.githubusercontent.com/arnauuuuuu/unified/main/.github/clave.ps1 | iex
#
# La app solo instala lo que va firmado con ella. Se guarda como secreto en GitHub, para firmar allí
# cada versión, y queda una copia en Documentos. Si ya existe, no crea otra: vuelve a copiar la misma.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $folder = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Unified'
    $key = Join-Path $folder 'clave-de-firma.key'

    if (-not (Test-Path $key)) {
        $temp = Join-Path ([IO.Path]::GetTempPath()) "unified-clave-$PID"
        New-Item -ItemType Directory -Force $temp, $folder | Out-Null
        try {
            # El programa oficial de Tauri, que es quien sabe hacerlas.
            $zip = Join-Path $temp 'tauri.zip'
            $url = 'https://github.com/tauri-apps/tauri/releases/download/tauri-cli-v2.13.1/cargo-tauri-x86_64-pc-windows-msvc.zip'
            Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
            # Con .NET, porque `Get-FileHash` y `Expand-Archive` son guiones y Windows puede tenerlos cerrados.
            $hash = [Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($zip))
            if ([BitConverter]::ToString($hash).Replace('-', '') -ne 'B4ECDDD30C3150E0C9CA829A2B65D8C56E03ADFB94BB9BB2437CAFB2C0B32F3C') {
                throw 'Lo descargado no es el programa que tocaba. No se ha creado ninguna clave.'
            }
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            [IO.Compression.ZipFile]::ExtractToDirectory($zip, $temp)
            # El PowerShell de Windows toma sus avisos por errores.
            $ErrorActionPreference = 'Continue'
            $log = & (Join-Path $temp 'cargo-tauri.exe') signer generate --ci --write-keys $key 2>&1
            $ErrorActionPreference = 'Stop'
            if ($LASTEXITCODE -eq -1073741515) {
                throw 'A tu Windows le falta una pieza de Microsoft. Instala https://aka.ms/vc14/vc_redist.x64.exe y repite el comando.'
            }
            if (-not (Test-Path $key)) { throw "No se ha podido crear la clave. $log" }
        }
        # Si el antivirus lo está mirando, no se deja borrar: es temporal y no pasa nada.
        finally { Remove-Item -Recurse -Force $temp -ErrorAction SilentlyContinue }
    }

    Set-Clipboard (Get-Content -Raw $key)
    Start-Process 'https://github.com/arnauuuuuu/unified/settings/secrets/actions/new'

    Write-Host @"

La clave está creada y copiada. En la página de GitHub que se ha abierto:

  1. Lo primero, en «Secret», pega la clave con Ctrl+V. Si antes copias otra cosa, se pierde.
  2. En «Name», escribe:  TAURI_SIGNING_PRIVATE_KEY
  3. Pulsa «Add secret».

Hay una copia en $key
Guárdala bien y no se la pases a nadie: con ella se podrían firmar versiones falsas.

"@
}
