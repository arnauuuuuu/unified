import os, random, subprocess, sys
root, crlf = sys.argv[1], sys.argv[2] == "crlf"
total = int(sys.argv[3]) if len(sys.argv) > 3 else 20000
random.seed(1)
nl = "\r\n" if crlf else "\n"
for i in range(total):
    d = f"{root}/d{i%200}"; os.makedirs(d, exist_ok=True)
    lines = [f"const v{random.randrange(10**9)} = {random.random()};" for _ in range(random.randrange(20, 160))]
    open(f"{d}/f{i}.js", "w", newline="").write(nl.join(lines) + nl)
g = lambda *a: subprocess.run(["git", "-C", root, "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True, capture_output=True)
g("init", "-q")
if crlf: g("config", "core.autocrlf", "true")
g("add", "-A"); g("commit", "-qm", "i")
