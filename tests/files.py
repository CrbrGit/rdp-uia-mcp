#!/usr/bin/env python3
"""Checks the optional file tool against a disposable Windows host, using a copy of your configuration.

usage: files.py [SERVER] [MEGABYTES]     size of the large file, default 20
Creates and deletes the folder %TEMP%\\rdpmcp-files.
"""
import hashlib, os, re, sys, tempfile, time
from live import Client

server = sys.argv[1] if len(sys.argv) > 1 else "target/debug/rdp-uia-mcp"
mb = int(sys.argv[2]) if len(sys.argv) > 2 else 20
bad = 0
def show(name, ok, detail=""):
    global bad; bad += not ok
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f"\n     {str(detail)[:600]!r}"), flush=True)

cfg = open(os.path.expanduser("~/.config/rdp-uia-mcp/config.toml")).read()
cfg = re.sub(r"(?m)^\s*files\s*=.*$", "", cfg)
if "[server]" not in cfg: cfg += "\n[server]\n"
# Not under /tmp, which is often kept in memory.
with tempfile.TemporaryDirectory(dir=os.path.expanduser("~")) as d:
    box = os.path.join(d, "transfer"); os.mkdir(box); conf = os.path.join(d, "config.toml")
    with open(os.open(conf, os.O_CREAT | os.O_WRONLY, 0o600), "w") as f: f.write(cfg.replace("[server]", f'[server]\nfiles = "{box}"', 1))
    def path(n): return os.path.join(box, n)
    def write(n, b): open(path(n), "wb").write(b); return hashlib.sha256(b).hexdigest().upper()
    c = Client([server, "--config", conf])
    def sha(p): return c.call("shell", command=f'(Get-FileHash "{p}").Hash')[0]
    W = r"%TEMP%\rdpmcp-files"; P = r"$env:TEMP\rdpmcp-files"
    c.call("shell", command=f"[void](mkdir {P} -Force)")
    small = write("note é 1.txt", "héllo\n".encode())
    t, e = c.call("file", op="to_windows", name="note é 1.txt", path=W); show("to a Windows folder, keeps the name", not e and "note é 1.txt" in t, t)
    show("content identical", sha(P + r"\note é 1.txt") == small)
    show("Windows cannot see the transfer folder", "note" not in c.call("shell", command=r"Get-ChildItem \\tsclient\rdpmcp -Recurse -Force | % Name")[0])
    new = write("note é 1.txt", b"second")
    t, e = c.call("file", op="to_windows", name="note é 1.txt", path=W); show("does not overwrite on Windows by itself", e and "exists" in t and sha(P + r"\note é 1.txt") == small, t)
    t, e = c.call("file", op="to_windows", name="note é 1.txt", path=W, replace=True); show("replaces when asked", not e and sha(P + r"\note é 1.txt") == new, t)
    big = write("big.bin", os.urandom(mb << 20)); start = time.time()
    t, e = c.call("file", op="to_windows", name="big.bin", path=W + r"\big.bin"); up = time.time() - start; show(f"{mb} MB to Windows", not e and sha(P + r"\big.bin") == big, t)
    start = time.time(); t, e = c.call("file", op="from_windows", path=W + r"\big.bin", name="back.bin"); down = time.time() - start
    show(f"{mb} MB from Windows", not e and hashlib.sha256(open(path("back.bin"), "rb").read()).hexdigest().upper() == big, t)
    print(f"     {mb/up:.0f} MB/s to Windows, {mb/down:.0f} MB/s back; reply: {len(t)} characters")
    t, e = c.call("file", op="from_windows", path=W + r"\note é 1.txt"); show("does not overwrite here by itself", e and "exists" in t, t)
    c.call("shell", command=f"[void](New-Item -ItemType File {P}\\empty.txt)")
    t, e = c.call("file", op="from_windows", path=W + r"\empty.txt"); show("empty file, name taken from the path", not e and os.path.getsize(path("empty.txt")) == 0, t)
    os.symlink("/etc/hostname", path("link"))
    for n in ("link", "../config.toml", ".hidden", "missing"):
        t, e = c.call("file", op="to_windows", name=n, path=W + r"\x"); show(f"refused: {n}", e, t)
    t, e = c.call("file", op="from_windows", path=W + r"\note é 1.txt", name="../out"); show("refused: writing outside the folder", e and not os.path.exists(os.path.join(d, "out")), t)
    for p in (W, W + r"\none.txt", "note.txt", r"C:\System Volume Information\x"):
        t, e = c.call("file", op="from_windows", path=p, name="y"); show(f"clear error: {p}", e and len(t) < 200, t); print("     " + t)
    t, e = c.call("shell", command=f"@(Get-ChildItem {P} -Force).Name -join ','"); show("no partial files on Windows", "part" not in t, t)
    t, _ = c.call("shell", command=f"Remove-Item -Recurse -Force {P}; Test-Path {P}"); show("Windows folder removed", t == "False", t)
    c.close()
    show("nothing left in the transfer folder", not [n for n in os.listdir(box) if n.startswith(".")], os.listdir(box))
print(f"{bad} failed"); sys.exit(bool(bad))
