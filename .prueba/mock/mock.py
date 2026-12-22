"""Servidor simulado de las API de Anthropic y OpenAI, solo para probar los CLI sin cuenta."""
import json, sys, threading, time, itertools, os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = os.environ["MOCK_LOG"]
os.makedirs(LOG, exist_ok=True)
n = itertools.count(1)

def flat(content):
    if isinstance(content, str):
        return content
    out = []
    for b in content or []:
        if isinstance(b, dict):
            out.append(b.get("text") or json.dumps(b.get("content", ""), ensure_ascii=False) if b.get("type") != "tool_use" else "")
    return "\n".join(o for o in out if o)

class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass

    def sse(self, events):
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("transfer-encoding", "chunked")
        self.end_headers()
        for e in events:
            if isinstance(e, (int, float)):
                time.sleep(e); continue
            data = f"event: {e['type']}\ndata: {json.dumps(e, ensure_ascii=False)}\n\n".encode()
            self.wfile.write(b"%x\r\n%s\r\n" % (len(data), data)); self.wfile.flush()
        self.wfile.write(b"0\r\n\r\n"); self.wfile.flush()

    def j(self, code, obj):
        d = json.dumps(obj).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(d))); self.end_headers(); self.wfile.write(d)

    def do_GET(self):
        i = next(n); open(f"{LOG}/{i:03d}-GET.txt", "w").write(self.path)
        self.j(404, {"error": {"message": "mock"}})

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length") or 0))
        i = next(n)
        enc = self.headers.get("content-encoding")
        if enc == "zstd":
            import subprocess
            raw = subprocess.run(["zstd", "-dc"], input=raw, capture_output=True).stdout
        elif enc == "gzip":
            import gzip; raw = gzip.decompress(raw)
        try: body = json.loads(raw or b"{}")
        except Exception: body = {"_raw": raw[:200].decode("latin1")}
        json.dump({"path": self.path, "headers": {k: v for k, v in self.headers.items() if k.lower() not in ("authorization", "x-api-key")}, "body": body},
                  open(f"{LOG}/{i:03d}-POST.json", "w"), ensure_ascii=False, indent=1)
        if self.path.startswith("/v1/messages/count_tokens"):
            return self.j(200, {"input_tokens": 100})
        import brain, importlib
        importlib.reload(brain)
        e = brain.error(body, "claude" if self.path.startswith("/v1/messages") else "gpt")
        if e: return self.j(*e)
        if self.path.startswith("/v1/messages"):
            return self.claude(body, i)
        if self.path.startswith("/v1/responses"):
            return self.gpt(body, i)
        self.j(404, {"error": {"message": "mock"}})

    # ---------- Anthropic ----------
    def claude(self, body, i):
        import brain
        blocks = brain.claude(body)
        ev = [{"type": "message_start", "message": {"id": f"msg_{i}", "type": "message", "role": "assistant", "model": body.get("model"), "content": [], "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 1200, "output_tokens": 1, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}}]
        stop = "end_turn"
        for k, b in enumerate(blocks):
            if b["type"] == "sleep": ev.append(b["s"]); continue
            idx = sum(1 for x in blocks[:k] if x["type"] != "sleep")
            if b["type"] == "text":
                ev += [{"type": "content_block_start", "index": idx, "content_block": {"type": "text", "text": ""}},
                       {"type": "content_block_delta", "index": idx, "delta": {"type": "text_delta", "text": b["text"]}},
                       {"type": "content_block_stop", "index": idx}]
            else:
                stop = "tool_use"
                ev += [{"type": "content_block_start", "index": idx, "content_block": {"type": "tool_use", "id": f"toolu_{i}_{idx}", "name": b["name"], "input": {}}},
                       {"type": "content_block_delta", "index": idx, "delta": {"type": "input_json_delta", "partial_json": json.dumps(b["input"], ensure_ascii=False)}},
                       {"type": "content_block_stop", "index": idx}]
        ev += [{"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 50}}, {"type": "message_stop"}]
        if not body.get("stream"):
            content = [({"type": "text", "text": b["text"]} if b["type"] == "text" else {"type": "tool_use", "id": f"toolu_{i}_{k}", "name": b["name"], "input": b["input"]}) for k, b in enumerate(b for b in blocks if b["type"] != "sleep")]
            return self.j(200, {"id": f"msg_{i}", "type": "message", "role": "assistant", "model": body.get("model"), "content": content, "stop_reason": stop, "stop_sequence": None, "usage": {"input_tokens": 1200, "output_tokens": 50}})
        self.sse(ev)

    # ---------- OpenAI ----------
    def gpt(self, body, i):
        import brain
        items = brain.gpt(body)
        ev = [{"type": "response.created", "response": {"id": f"resp_{i}"}}]
        for k, it in enumerate(items):
            if it.get("type") == "sleep": ev.append(it["s"]); continue
            it.setdefault("id", f"it_{i}_{k}")
            ev += [{"type": "response.output_item.added", "output_index": k, "item": it},
                   {"type": "response.output_item.done", "output_index": k, "item": it}]
        ev.append({"type": "response.completed", "response": {"id": f"resp_{i}", "usage": {"input_tokens": 1500, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 60, "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 1560}}})
        self.sse(ev)

if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8787
    ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
