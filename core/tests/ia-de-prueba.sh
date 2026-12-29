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
if [ -e "$here/interactivo" ]; then
    case "$me $*" in
        "claude --version") echo 2.1.355; exit ;;
        "gpt --version") echo 0.180.0; exit ;;
        "claude "*--safe-mode*) ;;
        "claude "*--input-format*)
            echo start >> "$here/claude.starts"
            while IFS= read -r line; do
                case "$line" in
                    *'"initialize"'*) echo '{"type":"control_response","response":{"request_id":"1","response":{}}}'; continue ;;
                esac
                echo '{"type":"system","subtype":"init","session_id":"uno","permissionMode":"auto"}'
                echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Ho"}}}'
                echo '{"type":"assistant","message":{"content":[{"type":"text","text":"Hola"}]}}'
                echo '{"type":"result","result":"Hola"}'
            done
            exit ;;
    esac
fi
echo "$*" >> "$here/$me.llamadas"
case "$*" in
    --version) [ "$me" = gpt ] && echo 0.150.0 || echo 1.0.0; exit ;;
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

# Lo que contestan Claude Code y Codex cuando se les pregunta por sus modelos.
numero() { printf '%s' "$1" | sed -n 's/.*"\(request_\)*id":"*\([0-9][0-9]*\).*/\2/p'; }
case "$me $*" in
    "claude "*--safe-mode*)
        niveles='"supportedEffortLevels":["low","medium","high"]'
        opus="\"displayName\":\"Opus\",\"resolvedModel\":\"claude-opus-5-6\",$niveles"
        haiku="\"displayName\":\"Haiku\",\"resolvedModel\":\"claude-haiku-5-5\",$niveles"
        while IFS= read -r line; do
            case "$line" in
                *'"initialize"'*) answer="{\"models\":[{\"value\":\"default\",$opus},{\"value\":\"opus\",$opus},{\"value\":\"haiku\",$haiku}]}" ;;
                *'"get_settings"'*)
                    answer='{"effective":{},"applied":{"model":"claude-opus-5-6","effort":"medium"}}'
                    # Un proyecto puede decir con cuál hay que trabajar en él.
                    [ -e .claude/settings.json ] &&
                        answer='{"effective":{"model":"haiku"},"applied":{"model":"claude-haiku-5-5","effort":"high"}}' ;;
                *) answer='{}' ;;
            esac
            echo "{\"type\":\"control_response\",\"response\":{\"request_id\":\"$(numero "$line")\",\"response\":$answer}}"
        done
        exit ;;
    "gpt app-server")
        niveles='[{"reasoningEffort":"low"},{"reasoningEffort":"high"}]'
        while IFS= read -r line; do
            case "$line" in
                *'"initialize"'*) answer='{"userAgent":"codex"}' ;;
                *'"thread/start"'*|*'"thread/resume"'*)
                    echo start >> "$here/gpt.starts"
                    answer='{"thread":{"id":"dos"},"sandbox":{"type":"workspaceWrite"},"approvalsReviewer":"auto_review"}' ;;
                *'"turn/start"'*)
                    echo turn >> "$here/gpt.turns"
                    [ -e "$here/corte" ] && exit 1
                    echo '{"id":"work","result":{"turn":{"id":"turn"}}}'
                    echo '{"method":"item/agentMessage/delta","params":{"threadId":"otro","turnId":"turn","delta":"Otra sesión"}}'
                    echo '{"method":"item/agentMessage/delta","params":{"threadId":"dos","turnId":"turn","delta":"Ho"}}'
                    echo '{"method":"item/completed","params":{"threadId":"dos","turnId":"turn","item":{"type":"agentMessage","id":"a","text":"Hola"}}}'
                    echo '{"method":"turn/completed","params":{"threadId":"dos","turn":{"id":"turn","status":"completed"}}}'
                    continue ;;
                *'"config/read"'*) answer='{"config":{"model":null,"model_reasoning_effort":null}}' ;;
                *'"model/list"'*) answer="{\"data\":[{\"model\":\"gpt-6\",\"displayName\":\"GPT-6\",\"isDefault\":true,\"defaultReasoningEffort\":\"low\",\"supportedReasoningEfforts\":$niveles}]}" ;;
                *'"initialized"'*) continue ;;
                *) answer='{}' ;;
            esac
            echo "{\"id\":$(numero "$line"),\"result\":$answer}"
        done
        exit ;;
esac

case $me in
    claude)
        prompt=$(cat) mode=acceptEdits
        case "$*" in *--resume*)
            if [ -e "$here/olvida" ]; then
                rm "$here/olvida"
                echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["No conversation found with session ID: sesion-claude"]}'
                exit 1
            fi ;;
        esac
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
        case "$*" in *" resume "*)
            if [ -e "$here/olvida" ]; then
                rm "$here/olvida"
                echo "Error: thread/resume failed: no rollout found for thread id sesion-gpt" >&2
                exit 1
            fi ;;
        esac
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
        # El modelo «rapido» no deja elegir cuánto razona.
        primero=listo razona=low
        [ -e "$here/$me-renovado" ] && primero=nuevo
        modelo=$primero
        pon() {
            niveles="{\"id\":\"thinking\",\"category\":\"thought_level\",\"currentValue\":\"$razona\",\"options\":[{\"value\":\"high\"},{\"value\":\"low\"}]}"
            opciones="{\"id\":\"model\",\"category\":\"model\",\"currentValue\":\"$modelo\",\"options\":[{\"value\":\"$primero\",\"name\":\"Listo 1\"},{\"value\":\"rapido\",\"name\":\"Rápido 1\"}]}"
            [ "$modelo" = rapido ] && opciones="[$opciones]" || opciones="[$opciones,$niveles]"
        }
        pon
        modes='{"currentModeId":"ask","availableModes":[{"id":"ask"},{"id":"default"},{"id":"yolo"},{"id":"auto"},{"id":"smart-approve"}]}'
        while IFS= read -r line; do
            id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
            case "$line" in
                *'"method":"initialize"'*) responde '{"authMethods":[{"id":"cached_token"}]}' ;;
                *'"method":"session/new"'*)
                    session="sesion-$me-$$"
                    if [ -e "$here/$me-sin-sesion" ]; then
                        echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32000,\"message\":\"Sign in to continue.\"}}"
                    else
                        responde "{\"sessionId\":\"$session\",\"modes\":$modes,\"configOptions\":$opciones}"
                    fi ;;
                *'"method":"session/set_config_option"'*)
                    valor=$(printf '%s' "$line" | sed 's/.*"value":"\([^"]*\)".*/\1/')
                    case "$line" in *'"configId":"model"'*) modelo=$valor ;; *) razona=$valor ;; esac
                    pon
                    responde "{\"configOptions\":$opciones}" ;;
                *'"method":"session/resume"'*)
                    if [ -e "$here/olvida" ]; then
                        rm "$here/olvida"
                        echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32002,\"message\":\"Session not found\"}}"
                    else
                        session=$(printf '%s' "$line" | sed 's/.*"sessionId":"\([^"]*\)".*/\1/')
                        # Se acuerda de lo último que se le puso.
                        modelo=rapido && pon
                        responde "{\"modes\":$modes,\"configOptions\":$opciones}"
                    fi ;;
                *'"method":"session/prompt"'*)
                    prompt=$(printf '%s' "$line" | sed 's/.*"text":"//; s/","type":"text".*//; s/\\"/"/g; s/\\n/\
/g')
                    escucha "$session modelo=$modelo razona=$razona"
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
