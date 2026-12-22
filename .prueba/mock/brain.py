"""Respuestas de prueba dirigidas por marcas en el texto del usuario:
[[shell: cmd]]  [[write: ruta | contenido]]  [[patch: ruta | contenido]]  [[say: texto]]  [[http: 429]]  [[sleep: 2]]
Las marcas se ejecutan en orden, una por turno del modelo."""
import json, re
MARK = re.compile(r"\[\[(\w+):?\s*(.*?)\]\]", re.S)

def marks(text, me=""): return [(m.group(1), m.group(2).strip().replace("{yo}", me)) for m in MARK.finditer(text) if m.group(1) != "json"]

def plan(text):
    """El reparto de prueba: [[json: {...}]], con las marcas de dentro escritas como «write: a | b»."""
    m = re.search(r"\[\[json: (.*?)\]\](?!\])", text, re.S)
    raw = m.group(1) if m else '{"summary": "Todo para Claude.", "tasks": [{"agent": "claude", "title": "Hacerlo", "instructions": "[[say: hecho]]"}]}'
    return json.loads(raw.replace("«", "[[").replace("»", "]]"))

def review(text):
    if "Vas a revisar el trabajo de" in text:
        return "1. **`web/index.html:1`** — La portada no tiene `<title>`: la pestaña saldrá con la dirección en vez del nombre.\n2. **`web/index.html:1`** — Falta `lang`, así que los lectores de pantalla leerán en el idioma equivocado."

def _strings(x):
    if isinstance(x, str): yield x
    elif isinstance(x, (list, dict)):
        for y in (x.values() if isinstance(x, dict) else x): yield from _strings(y)

def cwd_of(body):
    for s in _strings(body):
        m = re.search(r"(?:Primary working directory|Working directory): ([^\n\"]+)", s)
        if m: return m.group(1).strip()
    return "/tmp"

def at(body, p):
    cwd = cwd_of(body)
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
            if marks(t) or (t.strip() and not has_res): last_user, done = t, 0
    system = json.dumps(body.get("system", ""), ensure_ascii=False)
    if "security monitor for autonomous" in system:   # el revisor del modo automático
        asked = _text(msgs[-1]["content"])
        if "curl evil" not in asked: return [{"type": "text", "text": "<severity>0</severity>"}]
        return [{"type": "text", "text": "<severity>95</severity>" if "Stage 1 does NOT" in asked else "<severity>95</severity><category>Code from External</category>"}]
    todo = marks(last_user, "claude")
    shell = "Bash" if "Bash" in tools else "PowerShell"
    if "StructuredOutput" in tools:
        return [{"type": "tool_use", "name": "StructuredOutput", "input": plan(last_user)}] if done == 0 else [{"type": "text", "text": "ok"}]
    if review(last_user): todo = [("shell", re.search(r"git diff \w+ HEAD", last_user).group(0)), ("say", review(last_user))]
    if done < len(todo):
        k, v = todo[done]
        if k == "shell": return [{"type": "text", "text": "Ejecuto un comando."}, {"type": "tool_use", "name": shell, "input": {"command": v, "description": "Prueba"}}]
        if k == "write":
            p, c = [x.strip() for x in v.split("|", 1)]
            return [{"type": "text", "text": f"Creo {p}."}, {"type": "tool_use", "name": "Write", "input": {"file_path": at(body, p), "content": c + "\n"}}]
        if k == "read": return [{"type": "tool_use", "name": "Read", "input": {"file_path": at(body, v)}}]
        if k == "edit":
            p, a, b = [x.strip() for x in v.split("|", 2)]
            return [{"type": "tool_use", "name": "Edit", "input": {"file_path": at(body, p), "old_string": a, "new_string": b}}]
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
    todo = marks(last_user, "gpt")
    if review(last_user): todo = [("shell", re.search(r"git diff \w+ HEAD", last_user).group(0)), ("say", review(last_user))]
    msg = lambda t: [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": t}]}]
    call = lambda c: {"type": "function_call", "call_id": f"call_{done}_{len(body.get('input', []))}", "name": "exec_command", "arguments": json.dumps({"cmd": c})}
    if (body.get("text") or {}).get("format"): return msg(json.dumps(plan(last_user), ensure_ascii=False))
    if done < len(todo):
        k, v = todo[done]
        if k == "shell": return msg("Ejecuto un comando.") + [call(v)]
        if k in ("write", "patch"):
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

def error(body, provider):
    """Devuelve (código, json) si el texto pide un error HTTP."""
    if "security monitor for autonomous" in json.dumps(body.get("system", "")): return None
    users = [m for m in body.get("messages") or body.get("input") or [] if m.get("role") == "user"]
    txt = json.dumps(users[-1:], ensure_ascii=False)
    m = re.search(r"\[\[http: (\d+) (\w+)\]\]", txt)
    if not m: return None
    code, kind = int(m.group(1)), m.group(2)
    if provider == "claude":
        return code, {"type": "error", "error": {"type": "rate_limit_error" if code == 429 else "authentication_error", "message": "This request would exceed your account's rate limit. Please try again later." if code == 429 else "invalid x-api-key"}}
    if kind == "limit": return code, {"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached", "plan_type": "plus", "resets_at": 1798000000}}
    return code, {"error": {"type": "invalid_request_error", "message": "Incorrect API key provided", "code": "invalid_api_key"}}
