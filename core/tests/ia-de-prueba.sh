#!/bin/sh
# Hace de `claude` o de `codex` en las pruebas, según con qué nombre se la llame.
# Ejecuta las líneas del mensaje que empiecen por su nombre: "claude: …" o "gpt: …".
here=$(dirname "$0")
case "$*" in
    --version) echo "1.0.0"; exit ;;
    "auth status --json") echo '{"loggedIn": true}'; exit ;;
    "login status") exit ;;
esac
prompt=$(cat)
plan='{"summary":"A medias.","tasks":[
  {"agent":"claude","title":"Portada","instructions":"claude: juntas; echo portada > portada.html"},
  {"agent":"gpt","title":"IVA","instructions":"gpt: juntas; echo iva > iva.js"}]}'

if [ "$(basename "$0")" = claude ]; then
    me=claude other=gpt mode=acceptEdits
    case "$*" in *"--permission-mode auto"*) [ -e "$here/sin-auto" ] && mode=default || mode=auto ;; esac
    echo "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"sesion-claude\",\"permissionMode\":\"$mode\"}"
    acaba() { echo "{\"type\":\"result\",\"is_error\":false,\"result\":\"$1\"}"; exit; }
    sin_uso() { echo '{"type":"result","is_error":true,"api_error_status":429,"result":"Límite"}'; exit 1; }
else
    me=gpt other=claude
    echo '{"type":"thread.started","thread_id":"sesion-gpt"}'
    acaba() {
        echo "{\"type\":\"item.completed\",\"item\":{\"id\":\"item_1\",\"type\":\"agent_message\",\"text\":\"$1\"}}"
        echo '{"type":"turn.completed"}'
        exit
    }
    sin_uso() { echo '{"type":"turn.failed","error":{"message":"usage limit"}}'; exit 1; }
fi
printf '== %s\n%s\n' "$*" "$prompt" >> "$here/$me.log"

# Apunta el número de un proceso y dice en qué carpeta está, como los ve el sistema: en Windows,
# Git Bash los llama a su manera.
apunta() { cat "/proc/$1/winpid" 2>/dev/null > "$here/pid" || echo "$1" > "$here/pid"; }
carpeta() { pwd -W 2>/dev/null || pwd; }

# Solo sigue cuando la otra también está trabajando.
juntas() { touch "$here/$me.lista"; while [ ! -e "$here/$other.lista" ]; do sleep 0.02; done; }

case "$*" in
    *--json-schema*) printf '{"type":"result","is_error":false,"result":"","structured_output":%s}' "$plan" | tr '\n' ' '; echo; exit ;;
esac
eval "$(printf '%s\n' "$prompt" | sed -n "s/^$me: //p")"
acaba "Hecho por $me."
