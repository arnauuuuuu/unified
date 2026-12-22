#!/bin/sh
# Hace de cualquiera de las IA en las pruebas, según con qué nombre se la llame.
# Ejecuta las líneas del mensaje que empiecen por su nombre: "claude: …", "gpt: …", "kimi: …"
here=$(dirname "$0")
case $(basename "$0") in
    codex) me=gpt ;;
    agy) me=gemini ;;
    vibe-acp) me=mistral ;;
    *) me=$(basename "$0") ;;
esac
echo "$*" >> "$here/$me.llamadas"
case "$*" in
    --version) echo "1.0.0"; exit ;;
    "auth status --json") echo '{"loggedIn": true}'; exit ;;
    "login status" | "provider list") exit ;;
    models) echo "You are not authenticated."; exit ;;
esac

reparto='{"summary":"A medias.","tasks":[
  {"agent":"claude","title":"Portada","instructions":"claude: juntas 2; echo portada > portada.html"},
  {"agent":"gpt","title":"IVA","instructions":"gpt: juntas 2; echo iva > iva.js"}]}'
basta='{"summary":"Con una basta.","tasks":[{"agent":"gpt","title":"El color","instructions":"gpt: echo x > color.css"}]}'
todas='{"summary":"Entre todas.","tasks":[
  {"agent":"claude","title":"Portada","instructions":"claude: juntas 3; echo portada > portada.html"},
  {"agent":"gpt","title":"IVA","instructions":"gpt: juntas 3; echo iva > iva.js"},
  {"agent":"kimi","title":"Fotos","instructions":"kimi: juntas 3; echo fotos > fotos.html"}]}'
plan() {
    case "$prompt" in
        *"da a cada uno al menos una tarea"*) echo "$todas" ;;
        *"cosa pequeña"*) echo "$basta" ;;
        *) echo "$reparto" ;;
    esac | tr '\n' ' '
}

# Apunta el número de un proceso y dice en qué carpeta está, como los ve el sistema: en Windows,
# Git Bash los llama a su manera.
apunta() { cat "/proc/$1/winpid" 2>/dev/null > "$here/pid" || echo "$1" > "$here/pid"; }
carpeta() { pwd -W 2>/dev/null || pwd; }

# Solo sigue cuando hay tantas trabajando a la vez.
juntas() {
    touch "$here/$me.lista"
    while [ "$(ls "$here" | grep -c '\.lista$')" -lt "$1" ]; do sleep 0.02; done
}
escucha() { printf '== %s\n%s\n' "$1" "$prompt" >> "$here/$me.log"; }
trabaja() { eval "$(printf '%s\n' "$prompt" | sed -n "s/^$me: //p")"; }

case $me in
    claude)
        prompt=$(cat) mode=acceptEdits
        case "$*" in *"--permission-mode auto"*) [ -e "$here/sin-auto" ] && mode=default || mode=auto ;; esac
        echo "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"sesion-claude\",\"permissionMode\":\"$mode\"}"
        acaba() { echo "{\"type\":\"result\",\"is_error\":false,\"result\":\"$1\"}"; exit; }
        sin_uso() { echo '{"type":"result","is_error":true,"api_error_status":429,"result":"Límite"}'; exit 1; }
        escucha "$*"
        case "$*" in
            *--json-schema*)
                [ -e "$here/sin-reparto" ] && sin_uso
                while [ -e "$here/reparto-lento" ]; do sleep 0.02; done
                echo "{\"type\":\"result\",\"is_error\":false,\"result\":\"\",\"structured_output\":$(plan)}"
                exit ;;
        esac ;;
    gpt)
        prompt=$(cat)
        echo '{"type":"thread.started","thread_id":"sesion-gpt"}'
        acaba() {
            echo "{\"type\":\"item.completed\",\"item\":{\"id\":\"item_1\",\"type\":\"agent_message\",\"text\":\"$1\"}}"
            echo '{"type":"turn.completed"}'
            exit
        }
        sin_uso() { echo '{"type":"turn.failed","error":{"message":"usage limit"}}'; exit 1; }
        escucha "$*" ;;
    *)
        # Las demás hablan por ACP: una pregunta y una respuesta por línea.
        responde() { echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$1}"; }
        dice() {
            text=$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g')
            chunk="{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"$text\"}}"
            echo "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"$session\",\"update\":$chunk}}"
        }
        acaba() { dice "$1"; responde '{"stopReason":"end_turn"}'; exit; }
        sin_uso() { echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32000,\"message\":\"usage limit\"}}"; exit; }
        modes='{"currentModeId":"ask","availableModes":[{"id":"ask"},{"id":"default"},{"id":"yolo"},{"id":"auto"},{"id":"smart-approve"}]}'
        while IFS= read -r line; do
            id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
            case "$line" in
                *'"method":"initialize"'*) responde '{"authMethods":[{"id":"cached_token"}]}' ;;
                *'"method":"session/new"'*)
                    session="sesion-$me-$$"
                    responde "{\"sessionId\":\"$session\",\"modes\":$modes}" ;;
                *'"method":"session/resume"'*)
                    if [ -e "$here/olvida" ]; then
                        rm "$here/olvida"
                        echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32002,\"message\":\"Session not found\"}}"
                    else
                        session=$(printf '%s' "$line" | sed 's/.*"sessionId":"\([^"]*\)".*/\1/')
                        responde "{\"modes\":$modes}"
                    fi ;;
                *'"method":"session/prompt"'*)
                    prompt=$(printf '%s' "$line" | sed 's/.*"text":"//; s/","type":"text".*//; s/\\"/"/g; s/\\n/\
/g')
                    escucha "$session"
                    case "$prompt" in *"JSON que cumpla este esquema"*) acaba "$(plan)" ;; esac
                    trabaja
                    acaba "Hecho por $me." ;;
                *'"method":"'*) [ -z "$id" ] || responde '{}' ;;
            esac
        done
        exit ;;
esac
trabaja
acaba "Hecho por $me."
