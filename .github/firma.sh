#!/usr/bin/env bash
# Firma los archivos que se le digan, con la clave guardada en el secreto TAURI_SIGNING_PRIVATE_KEY
# del repositorio, y comprueba que la app los dará por buenos. Deja cada firma al lado, en un .sig.
set -euo pipefail

fail() {
  echo "::error::$1"
  exit 1
}

# Al pegarla se cuela a veces un salto de línea.
TAURI_SIGNING_PRIVATE_KEY=${TAURI_SIGNING_PRIVATE_KEY//[[:space:]]/}
[ -n "$TAURI_SIGNING_PRIVATE_KEY" ] ||
  fail "Falta el secreto TAURI_SIGNING_PRIVATE_KEY. Se crea una vez, con .github/clave.ps1."

version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
public=$(jq -r .plugins.updater.pubkey app/tauri.conf.json | base64 --decode 2> /dev/null | tail -n1) ||
  fail "En app/tauri.conf.json falta la clave pública: es lo que hay en clave-de-firma.key.pub, al lado de la privada."
command -v minisign > /dev/null || { sudo apt-get update -q && sudo apt-get install -yq minisign; } > /dev/null

for file in "$@"; do
  npx --yes "$TAURI" signer sign --password "" --app-version "$version" "$file" > /dev/null ||
    fail "Lo que hay en el secreto TAURI_SIGNING_PRIVATE_KEY no es la clave. Cópiala otra vez con .github/clave.ps1."
  base64 --decode "$file.sig" > "$file.minisig"
  minisign -VQm "$file" -P "$public" > /dev/null ||
    fail "La clave del secreto no es la pareja de la que lleva la app en tauri.conf.json: quien ya tenga Unified no podría actualizarse."
  rm "$file.minisig"
done
