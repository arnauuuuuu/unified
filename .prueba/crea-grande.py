import os, random, subprocess, sys
# uso: crea-grande.py carpeta lf|crlf [archivos]   Con crlf queda como lo deja Git para Windows: CRLF en el disco y LF en git.
root, crlf = sys.argv[1], sys.argv[2] == "crlf"
total = int(sys.argv[3]) if len(sys.argv) > 3 else 20000
random.seed(1)
files = []
for i in range(total):
    d = f"{root}/d{i%200}"; os.makedirs(d, exist_ok=True)
    lines = [f"const v{random.randrange(10**9)} = {random.random()};" for _ in range(random.randrange(20, 160))]
    files.append((f"{d}/f{i}.js", "\n".join(lines) + "\n")); open(files[-1][0], "w", newline="").write(files[-1][1])
g = lambda *a: subprocess.run(["git", "-C", root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.bigFileThreshold=1", *a], check=True, capture_output=True)
g("init", "-q"); g("config", "core.autocrlf", "false"); g("add", "-A"); g("commit", "-qm", "i")
if crlf:
    g("config", "core.autocrlf", "true")
    for path, text in files: open(path, "w", newline="").write(text.replace("\n", "\r\n"))
