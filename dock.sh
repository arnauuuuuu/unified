#!/bin/bash
# ¿Se vuelve a abrir siempre? Se cierra Unified y se abre con la misma orden que usa al actualizarse. Y qué dice el Dock.
A=/Applications/Unified.app; export LC_ALL=en_US.UTF-8
espera() { for i in $(seq 150); do p=$(pgrep -x unified | grep -vx "${1:-0}"); [ -n "$p" ] && { echo "$p"; return; }; sleep 0.1; done; }
ventana() { for i in $(seq 100); do n=$(osascript -e 'tell application "System Events" to count windows of process "unified"' 2>/dev/null); [ "${n:-0}" -ge 1 ] && return; sleep 0.1; done; echo "   sin ventana"; }
iconos() { osascript -e 'tell application "System Events" to tell process "Dock" to get value of attribute "AXIsApplicationRunning" of (every UI element of list 1 whose name is "Unified")' 2>&1; }
sw_vers -productVersion; uname -m
defaults write com.apple.dock persistent-apps -array; killall Dock; sleep 3; echo "iconos antes de abrirla: [$(iconos)]"
open $A; v=$(espera); ventana; sleep 3; echo "abierta: $v · iconos: [$(iconos)]"
bien=0; reintentos=0
for n in $(seq 20); do t=$(python3 -c 'import time; print(time.time())')
  /bin/sh -c 'while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; open "$1" || { echo "   al primer intento, no"; sleep 1; open "$1"; }' "$v" $A > /tmp/p/orden.txt 2>&1 &
  kill "$v"; nuevo=$(espera "$v"); wait; grep -q 'primer intento' /tmp/p/orden.txt && { reintentos=$((reintentos + 1)); cat /tmp/p/orden.txt; }
  if [ -n "$nuevo" ]; then ventana; bien=$((bien + 1)); d=$(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true'); echo "$n: $v → $nuevo · con ventana en $(python3 -c "import time; print(round(time.time() - $t, 1))") s · delante: $d · iconos: [$(iconos)]"; v=$nuevo; else echo "$n: ✗ no se ha vuelto a abrir"; cat /tmp/p/orden.txt; open $A; v=$(espera); fi
done
echo "se vuelve a abrir: $bien de 20 · con segundo intento: $reintentos"
echo "== sin esperar a que se cierre del todo, para comparar"; mal=0
for n in $(seq 12); do ventana; kill -9 "$v"; open $A > /tmp/p/orden.txt 2>&1 || { mal=$((mal + 1)); head -n 1 /tmp/p/orden.txt | cut -c1-160; sleep 1; open $A; }; v=$(espera "$v"); done; echo "falla: $mal de 12"
screencapture -x /tmp/p/r/final.png; kill "$v"
