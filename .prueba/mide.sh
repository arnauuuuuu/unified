# Compara formas de guardar la primera foto del proyecto (archivos con CRLF, como en Git para Windows).
P="$1"; M="$2"; W="$(cygpath -w "$P" 2>/dev/null || echo "$P")"
COMUN=(-c core.quotepath=off -c core.longpaths=true -c core.fsmonitor=false -c core.hooksPath=/dev/null)
ms() { echo $(( ($(date +%s%N) - $1) / 1000000 )); }
prueba() {
  local n="$1"; shift; local g="$M/$n.git"; git init -q --bare "$g"; mkdir -p "$g/info"
  echo '* -text -ident -filter !working-tree-encoding' > "$g/info/attributes"; echo "${W//\\//}/.git/objects" > "$g/objects/info/alternates"
  local t=$(date +%s%N)
  (cd "$P" && GIT_DIR="$g" GIT_WORK_TREE="$W" GIT_INDEX_FILE="$g/proyecto.index" git "${COMUN[@]}" "$@" add --all --ignore-errors -- .); echo "$n: guardar $(ms $t) ms ($(find "$g/objects" -type f | wc -l) archivos)"
}
copia() {
  local g="$M/$1.git" d="$M/copia-$1-$2"; local tree=$(GIT_DIR="$g" GIT_INDEX_FILE="$g/proyecto.index" git write-tree)
  local c=$(GIT_DIR="$g" git -c user.name=t -c user.email=t@t commit-tree $tree -m x); local t=$(date +%s%N)
  GIT_DIR="$g" git "${COMUN[@]}" -c checkout.workers=$2 worktree add --quiet --detach "$(cygpath -w "$d" 2>/dev/null || echo "$d")" $c; echo "   crear la copia desde $1 con workers=$2: $(ms $t) ms"
}
mkdir -p "$M"
prueba sueltos -c core.fsyncMethod=batch
prueba sueltos-sin-esperar -c core.fsync=none
prueba paquete -c core.fsyncMethod=batch -c core.bigFileThreshold=1
prueba paquete-rapido -c core.fsyncMethod=batch -c core.bigFileThreshold=1 -c core.compression=1
copia sueltos 0; copia paquete 0; copia paquete 1
t=$(date +%s%N); rm -rf "$M/copia-paquete-0"; echo "   borrar una copia: $(ms $t) ms"
t=$(date +%s%N); rm -rf "$M/sueltos.git"; echo "   borrar el espejo de sueltos: $(ms $t) ms"
rm -rf "$M"
