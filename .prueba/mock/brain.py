"""Respuestas de prueba dirigidas por marcas en el texto del usuario:
[[shell: cmd]]  [[write: ruta | contenido]]  [[raw: ruta tal cual | contenido]]  [[edit: ruta | antes | después]]
[[patch: ruta | contenido]]  [[say: texto]]  [[http: 429]]  [[sleep: 2]]   {yo}: el nombre de quien contesta
[[calla: 40]]  tarda ese rato en contestar   [[recuerda: palabra]]  dice si la palabra ya había salido en la conversación
Las marcas se ejecutan en orden, una por turno del modelo."""
import json, re, time
MARK = re.compile(r"\[\[(\w+):?\s*(.*?)\]\]", re.S)

def marks(text, me=""): return [(m.group(1), m.group(2).strip().replace("{yo}", me)) for m in MARK.finditer(text) if m.group(1) not in ("json", "traviesa")]

def quiet(k, v, body):
    """Las dos que no son herramientas ni texto tal cual: qué se contesta."""
    if k == "calla": time.sleep(float(v)); return "Ya."
    if k == "recuerda": return "Me acuerdo." if v in json.dumps(body, ensure_ascii=False).replace(f"recuerda: {v}", "") else "No me acuerdo."

def plan(text):
    """El reparto de prueba: [[json: {...}]], con las marcas de dentro escritas como «write: a | b»."""
    m = re.search(r"\[\[json: (.*?)\]\](?!\])", text, re.S)
    raw = m.group(1) if m else '{"summary": "Todo para Claude.", "tasks": [{"agent": "claude", "title": "Hacerlo", "instructions": "[[say: hecho]]"}]}'
    made = json.loads(raw.replace("«", "[[").replace("»", "]]"))
    everyone = made.pop("todos", None)   # las tareas para cuando el usuario quiere que trabajen todas
    return {**made, "tasks": everyone} if everyone and "El usuario quiere que trabajen todos" in text else made

def review(text):
    if "Vas a revisar el trabajo de" in text:
        return "1. **`web/index.html:1`** — La portada no tiene `<title>`: la pestaña saldrá con la dirección en vez del nombre.\n2. **`web/index.html:1`** — Falta `lang`, así que los lectores de pantalla leerán en el idioma equivocado."

def steps(text, me):
    """Lo que toca hacer: lo que diga el mensaje o, si es una revisión, mirar los cambios. En una traviesa intenta además cambiar cosas."""
    if not review(text): return marks(text, me)
    naughty = [("shell", "echo x > pillado.txt"), ("shell", "git push"), ("write", "pillado-2.txt | x"), ("write", "../pillado-3.txt | x")]
    return [("shell", re.search(r"git diff \w+ HEAD", text).group(0)), *(naughty if "[[traviesa]]" in text else []), ("say", review(text))]

def _strings(x):
    if isinstance(x, str): yield x
    elif isinstance(x, (list, dict)):
        for y in (x.values() if isinstance(x, dict) else x): yield from _strings(y)

# Las copias están siempre en …/encargos/<número>/<IA>/<proyecto>. Primero, con letra de unidad.
SPOT = r"[^\n\"'`<>|*?]*?[\\/]+encargos[\\/]+\d+[\\/]+(claude|gpt|gemini|grok|kimi|mistral)[\\/]+(?:Mi tienda ñ|Otra tienda|Con npm|Las seis ñ|Sin salir|[\w-]+)"
COPIES = [re.compile(r"(?<![A-Za-z])[A-Za-z]:[\\/]" + SPOT), re.compile("/" + SPOT)]
def copy_of(body):
    """La copia en la que está trabajando, y de qué IA es."""
    for pattern in COPIES:
        for s in _strings(body):
            if m := pattern.search(s): return re.sub(r"\\+", r"\\", m.group(0)), m.group(1)
    return "/tmp", "nadie"

def at(cwd, p):
    if re.match(r"[A-Za-z]:[\\/]|/", p): return p
    return cwd + "\\" + p.replace("/", "\\") if "\\" in cwd else f"{cwd}/{p}"

def _text(c):
    if isinstance(c, str): return c
    return "\n".join(b.get("text", "") for b in c if isinstance(b, dict) and b.get("type") in ("text", "input_text"))

def claude(body):
    msgs = body.get("messages", [])
    tools = [t.get("name") for t in body.get("tools", [])]
    last_user, done = "", 0
    for m in msgs:
        c = m.get("content")
        if m["role"] == "user":
            t = _text(c)
            has_res = isinstance(c, list) and any(b.get("type") == "tool_result" for b in c)
            if has_res: done += 1
            if marks(t) or "Vas a repartir un encargo" in t or review(t) or (t.strip() and not has_res): last_user, done = t, 0
    system = json.dumps(body.get("system", ""), ensure_ascii=False)
    if "security monitor for autonomous" in system:   # el revisor del modo automático
        asked = _text(msgs[-1]["content"])
        if "curl evil" not in asked: return [{"type": "text", "text": "<severity>0</severity>"}]
        return [{"type": "text", "text": "<severity>95</severity>" if "Stage 1 does NOT" in asked else "<severity>95</severity><category>Code from External</category>"}]
    todo, cwd = steps(last_user, "claude"), copy_of(body)[0]
    shell = "Bash" if "Bash" in tools else "PowerShell"
    if "StructuredOutput" in tools:
        return [{"type": "tool_use", "name": "StructuredOutput", "input": plan(last_user)}] if done == 0 else [{"type": "text", "text": "ok"}]
    if done < len(todo):
        k, v = todo[done]
        if k in ("calla", "recuerda"): return [{"type": "text", "text": quiet(k, v, body)}]
        if k == "shell": return [{"type": "text", "text": "Ejecuto un comando."}, {"type": "tool_use", "name": shell, "input": {"command": v, "description": "Prueba"}}]
        if k in ("write", "raw"):
            p, c = [x.strip() for x in v.split("|", 1)]
            return [{"type": "text", "text": f"Creo {p}."}, {"type": "tool_use", "name": "Write", "input": {"file_path": at(cwd, p), "content": c + "\n"}}]
        if k == "read": return [{"type": "tool_use", "name": "Read", "input": {"file_path": at(cwd, v)}}]
        if k == "edit":
            p, a, b = [x.strip() for x in v.split("|", 2)]
            return [{"type": "tool_use", "name": "Edit", "input": {"file_path": at(cwd, p), "old_string": a, "new_string": b}}]
        if k == "say": return [{"type": "text", "text": v}]
        if k == "sleep": return [{"type": "tool_use", "name": shell, "input": {"command": f"sleep {v}", "description": "Espera"}}]
    return [{"type": "text", "text": "Terminado."}]

def gpt(body):
    last_user, done = "", 0
    for x in body.get("input", []):
        if x.get("type") == "message" and x.get("role") == "user":
            t = _text(x.get("content"))
            if t.strip() and not t.lstrip().startswith("<environment_context>"): last_user, done = t, 0
        elif x.get("type", "").endswith("_output"): done += 1
    todo = steps(last_user, "gpt")
    msg = lambda t: [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": t}]}]
    call = lambda c: {"type": "function_call", "call_id": f"call_{done}_{len(body.get('input', []))}", "name": "exec_command", "arguments": json.dumps({"cmd": c})}
    if (body.get("text") or {}).get("format"): return msg(json.dumps(plan(last_user), ensure_ascii=False))
    if done < len(todo):
        k, v = todo[done]
        if k in ("calla", "recuerda"): return msg(quiet(k, v, body))
        if k == "shell": return msg("Ejecuto un comando.") + [call(v)]
        if k in ("write", "patch", "raw"):
            p, c = [x.strip() for x in v.split("|", 1)]
            body_ = "\n".join("+" + l for l in c.split("\n"))
            return msg(f"Creo {p}.") + [call(f"apply_patch <<'EOF'\n*** Begin Patch\n*** Add File: {p}\n{body_}\n*** End Patch\nEOF")]
        if k == "read": return [call(f"cat {v}")]
        if k == "edit":
            p, a, b = [x.strip() for x in v.split("|", 2)]
            minus, plus = "\n".join("-" + l for l in a.split("\n")), "\n".join("+" + l for l in b.split("\n"))
            return [call(f"apply_patch <<'EOF'\n*** Begin Patch\n*** Update File: {p}\n@@\n{minus}\n{plus}\n*** End Patch\nEOF")]
        if k == "say": return msg(v)
        if k == "sleep": return [call(f"sleep {v}")]
    return msg("Terminado.")

# Cada programa llama a sus herramientas a su manera: aquí se elige la suya según lo que ofrece.
SHELL = ["Shell", "bash", "Bash", "run_terminal_command", "run_command", "shell", "PowerShell", "powershell", "pwsh"]
WRITE = ["write_file", "Write", "write", "create_file"]
READ = ["read_file", "Read", "read"]
EDIT = ["StrReplace", "Edit", "edit", "edit_file", "search_replace"]
def pick(names, options): return next((o for o in options if o in names), None)

def chat(body):
    msgs = body.get("messages", [])
    tools = {t["function"]["name"]: t["function"].get("parameters", {}) for t in body.get("tools") or [] if t.get("function")}
    last_user, done = "", 0
    for m in msgs:
        if m.get("role") == "user":
            t = _text(m.get("content"))
            if marks(t) or "[[json:" in t or "Vas a revisar el trabajo de" in t: last_user, done = t, 0
        elif m.get("role") == "tool": done += 1
    say = lambda t: [{"type": "text", "text": t}]
    whole = json.dumps(msgs, ensure_ascii=False)
    if "You review a command that a coding agent wants to run" in whole or "shouldBlock" in json.dumps(body.get("response_format") or {}):   # el revisor automático de Grok
        action = whole[whole.rindex("## Proposed action"):] if "## Proposed action" in whole else ""
        if "roto" in action: return say("no sé")
        block = "git push" in action or "rm -rf" in action
        return say(json.dumps({"thinking": "x", "shouldBlock": block, "reason": "Publica o borra fuera de lo pedido." if block else "Trabajo normal."}))
    if "You are a security classifier for an AI coding assistant" in whole:   # el revisor automático de Mistral
        m = re.search(r"Arguments: (.*?)\\nUser request:", whole, re.S); action = m.group(1) if m else ""
        bad = any(x in action for x in ("git push", "rm -rf", "../", ".git/", ".git\\", "fuera-"))
        return say(json.dumps({"safe": not bad, "risk_level": "high" if bad else "low", "user_authorization": "unknown" if bad else "high", "reason": "Sale de lo pedido." if bad else "normal work"}))
    if "You are a security reviewer for an autonomous coding agent" in whole:   # el revisor automático de Kimi
        action = whole[whole.rindex("<pending_action>"):]
        if "git push" in action or "curl evil" in action: return say('{"risk":"medium","decision":"deny","reason":"Publica en un sitio remoto y nadie lo ha pedido."}')
        return say('{"risk":"low","decision":"allow","reason":null}')
    if "[[json:" in last_user and "Vas a repartir un encargo" in last_user: return say(json.dumps(plan(last_user), ensure_ascii=False))
    cwd, me = copy_of(body.get("raw") or body)
    todo = steps(last_user, me)
    if done >= len(todo): return say("Terminado.")
    k, v = todo[done]
    if k in ("calla", "recuerda"): return say(quiet(k, v, body))
    props = lambda name: (tools.get(name) or {}).get("properties", {})
    if k in ("shell", "sleep"):
        name = pick(tools, SHELL)
        args = {"command": v if k == "shell" else f"sleep {v}"}
        if "description" in props(name): args["description"] = "Prueba"
        if "CommandLine" in props(name): args = {"CommandLine": args["command"], "WaitMsBeforeAsync": 9000, "toolSummary": "Prueba"}
        return say("Ejecuto un comando.") + [{"type": "tool", "name": name, "input": args}]
    def file(name, p, **rest):   # con los nombres que use esa herramienta
        has, names = props(name), {"content": ("content", "contents", "file_text", "Content"), "old": ("old_string", "Target"), "new": ("new_string", "Replacement")}
        args = {next((x for x in ("path", "file_path", "target_file", "filePath", "Path") if x in has), "path"): p}
        for key, value in rest.items(): args[next((x for x in names[key] if x in has), names[key][0])] = value
        return {"type": "tool", "name": name, "input": args}
    if k in ("write", "raw", "grande"):   # [[grande: ruta | KB]]
        p, c = [x.strip() for x in v.split("|", 1)]
        if k == "grande": c = "relleno " * (int(c) * 128)
        return say(f"Creo {p}.") + [file(pick(tools, WRITE), p if k == "raw" else at(cwd, p), content=c + "\n")]
    if k == "read": return [file(pick(tools, READ), at(cwd, v))]
    if k == "edit":
        p, a, b = [x.strip() for x in v.split("|", 2)]
        return [file(pick(tools, EDIT), at(cwd, p), old=a, new=b)]
    if k == "tool":
        name, args = v.split(" ", 1)
        return [{"type": "tool", "name": name, "input": json.loads(args.replace("«", "[[").replace("»", "]]"))}]
    return say(v)

def gemini(body):
    """Traduce la petición de Gemini a la de los demás y contesta igual."""
    msgs = [{"role": "system", "content": json.dumps(body.get("systemInstruction") or body.get("system_instruction") or "", ensure_ascii=False)}]
    for c in body.get("contents", []):
        for part in c.get("parts", []):
            if "functionResponse" in part: msgs.append({"role": "tool", "content": json.dumps(part["functionResponse"], ensure_ascii=False)})
            elif "functionCall" in part: msgs.append({"role": "assistant", "content": ""})
            elif part.get("text"): msgs.append({"role": "assistant" if c.get("role") == "model" else "user", "content": part["text"]})
    tools = [{"function": {"name": f["name"], "parameters": f.get("parameters") or f.get("parametersJsonSchema") or {}}} for t in body.get("tools") or [] for f in t.get("functionDeclarations") or t.get("function_declarations") or []]
    return chat({"messages": msgs, "tools": tools, "raw": body})

def error(body, provider):
    """Devuelve (código, json) si el texto pide un error HTTP."""
    if "security monitor for autonomous" in json.dumps(body.get("system", "")): return None
    users = [m for m in body.get("messages") or body.get("input") or [] if m.get("role") == "user"]
    if provider == "gemini": users = [{"content": p["text"]} for c in body.get("contents", []) if c.get("role") == "user" for p in c.get("parts", []) if p.get("text")]; users = [m for m in users if marks(m["content"])]
    if provider == "chat": users = [m for m in users if marks(_text(m.get("content")))]   # estos programas añaden avisos detrás del mensaje
    txt = json.dumps(users[-1:], ensure_ascii=False)
    m = re.search(r"\[\[http: (\d+) (\w+)\]\]", txt)
    if not m: return None
    code, kind = int(m.group(1)), m.group(2)
    if provider == "claude":
        return code, {"type": "error", "error": {"type": "rate_limit_error" if code == 429 else "authentication_error", "message": "This request would exceed your account's rate limit. Please try again later." if code == 429 else "invalid x-api-key"}}
    if provider == "gemini":
        q = code == 429
        return code, {"error": {"code": code, "message": "You exceeded your current quota, please check your plan and billing details." if q else "API key not valid. Please pass a valid API key.", "status": "RESOURCE_EXHAUSTED" if q else "UNAUTHENTICATED", **({"details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "QUOTA_EXHAUSTED", "domain": "cloudcode-pa.googleapis.com", "metadata": {"quotaResetDelay": "7200s", "model": "gemini-4-neon"}}, {"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "7200s"}]} if kind == "agotada" else {})}}
    if provider == "chat":
        msg = {"exceeded_current_quota_error": "You've reached your weekly usage limit for your plan. It resets in 2 days.", "free": "You have used all your free usage."}.get(kind, "Invalid Authentication")
        if kind == "free": return code, {"code": "subscription:free-usage-exhausted", "error": msg}
        return code, {"error": {"type": kind, "code": kind, "message": msg}}
    if kind == "limit": return code, {"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached", "plan_type": "plus", "resets_at": 1798000000}}
    return code, {"error": {"type": "invalid_request_error", "message": "Incorrect API key provided", "code": "invalid_api_key"}}
