#!/bin/bash
# Qué pasa con el icono del Dock al cambiar la app por otra mientras está abierta: como lo hace ahora y cerrando antes de abrir.
R=/tmp/p/r; mkdir -p $R; A=/Applications/Unified.app; export TMPDIR=${TMPDIR:-/tmp/}
foto() { screencapture -x "$R/$1.png"; }
dock() { osascript -e 'tell application "System Events" to tell process "Dock"
  set out to ""
  repeat with e in UI elements of list 1
    if name of e is "Unified" then set out to out & "      icono: abierta=" & (value of attribute "AXIsApplicationRunning" of e) & " " & (value of attribute "AXURL" of e) & linefeed
  end repeat
  return out
end tell' 2>&1; }
estado() { echo "   $1 · procesos: $(pgrep -x unified | tr '\n' ' ')"; dock; foto "$2"; }
cierra() { for p in $(pgrep -x unified); do kill $p; done; for i in $(seq 50); do pgrep -x unified > /dev/null || break; sleep 0.1; done; }
cambia() { nueva=$(mktemp -d "${TMPDIR}tauri_updated_appXXXXXX"); cp -R $A/ "$nueva/"; python3 - "$A" "$nueva" <<'P'
import ctypes, sys
c = ctypes.CDLL(None, use_errno=True); r = c.renamex_np(sys.argv[1].encode(), sys.argv[2].encode(), 2); print('   cambio de golpe:', r, ctypes.get_errno())
P
rm -rf "$nueva"; touch $A; }
limpia() { cierra; defaults delete com.apple.dock recent-apps 2>/dev/null; defaults write com.apple.dock persistent-apps -array; [ "$1" = fijada ] && defaults write com.apple.dock persistent-apps -array-add "<dict><key>tile-data</key><dict><key>file-data</key><dict><key>_CFURLString</key><string>$A</string><key>_CFURLStringType</key><integer>0</integer></dict></dict></dict>"; killall Dock; sleep 4; }
sw_vers -productVersion; uname -m; ls -d $A
for fijada in suelta fijada; do for modo in ahora cerrando; do n=$fijada-$modo; echo "== $n"; limpia $fijada
  open $A; sleep 6; viejo=$(pgrep -x unified); estado "abierta" $n-1; cambia
  if [ $modo = ahora ]; then /usr/bin/open -n -g $A; kill $viejo; else kill $viejo; while kill -0 $viejo 2>/dev/null; do sleep 0.05; done; /usr/bin/open $A; fi
  sleep 6; estado "cambiada y vuelta a abrir" $n-2; echo "   delante: $(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true')"
  cierra; sleep 2; estado "cerrada" $n-3
  if [ $fijada = fijada ]; then osascript -e 'tell application "System Events" to tell process "Dock" to click (first UI element of list 1 whose name is "Unified")' > /dev/null 2>&1; sleep 6; else open $A; sleep 6; fi; estado "abierta otra vez, desde el Dock si está fijada" $n-4
done; done; cierra; defaults read com.apple.dock persistent-apps | head -40
