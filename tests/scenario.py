#!/usr/bin/env python3
"""End-to-end checks against a disposable Windows host. Creates and deletes %TEMP%\\rdpmcp-test.txt."""
import base64, re, sys, time
from live import Client

c = Client([sys.argv[1] if len(sys.argv) > 1 else "target/debug/rdp-uia-mcp"])
bad = 0
def show(name, ok, detail=""):
    global bad; bad += not ok
    print(f"{'PASS' if ok else 'FAIL'} {name}" + (f"\n     {detail[:900]!r}" if not ok or "-v" in sys.argv else ""), flush=True)
def do(*steps, **k): return c.call("act", steps=list(steps), **k)
def ref(q, role="", scope=""):
    t, _ = c.call("find", query=q, role=role, scope=scope); m = re.match(r"(e\d+) ", t); return m and m[1]
PATH = r"$env:TEMP\rdpmcp-test.txt"
start = time.time()

t, e = c.call("session", op="connect"); show("connect", not e, t)
if e: sys.exit(1)
t, e = c.call("look"); show("first look is not the script's own console", "conhost" not in t and "PowerShell" not in t, t)
show("first look tells about other windows", "other windows" in t, t)
c.call("shell", command=f"Remove-Item {PATH} -ErrorAction SilentlyContinue")
if c.call("shell", command="@(Get-Process notepad -ErrorAction SilentlyContinue).Count")[0] != "0": sys.exit("Notepad is already open on the host; close it first, this test ends Notepad")
t, e = c.call("window", op="list"); show("helper window hidden", "PowerShell" not in t, t)
t, e = c.call("shell", command=f"Set-Content {PATH} 'start'; Start-Process notepad {PATH}"); show("shell", not e, t)
t, e = c.call("wait_for", query="Text editor"); show("notepad opened", not e, t)
ed = ref("Text editor"); c.call("look")
TEXT = 'Bonjour é à ç € "quotes" #1'
t, e = do({"do": "set", "id": ed, "value": TEXT}); show("set text, only changes reported", not e and "changes" in t and TEXT.replace('"', '\\"') in t and len(t) < 900, t)
t, e = do({"do": "focus", "id": ed}, {"do": "key", "keys": "ctrl+end"}, {"do": "type", "text": "\nligne 2 ü"}); show("type accents and newline", not e and "ligne 2 ü" in t, t)
LONG = "teh wrod (a) fox_2 @ C:\\Temp é à ü ç €uro 'ok'? ~| {x}=[1+2];\n" * 3
c.call("shell", command="Set-Clipboard 'keep me'")
do({"do": "set", "id": ed, "value": ""}, {"do": "paste", "id": ed, "text": LONG}, look=False); t, e = c.call("look", full=True); show("multi-line paste exact", LONG.strip().replace("\n", "\\n")[:190] in t, t)
t, e = c.call("shell", command="Get-Clipboard"); show("clipboard restored", t == "keep me", t)
do({"do": "set", "id": ed, "value": TEXT + "\nligne 2 ü"})
t, e = do({"do": "invoke", "id": ref("File", "menuitem")}); m = re.search(r'(e\d+) menuitem "Save[^"]*"', t); show("menu opens and is readable", bool(m), t)
if m: t, e = do({"do": "invoke", "id": m[1]}); show("menu item saves", not e, t)
t, e = c.call("shell", command=f"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Content -Encoding UTF8 -Raw {PATH}"); show("file content exact", t.replace("\r", "") == TEXT + "\nligne 2 ü", t)
t, e = do({"do": "key", "keys": "ctrl+f"}, {"do": "wait", "ms": 700}); show("find box appears", "+ " in t or "win " in t, t)
t, e = do({"do": "invoke", "id": "e999999"}, {"do": "key", "keys": "esc"}); show("unknown id is refused", e and "stale_ref" in t and "1 later steps not run" in t, t)
t, e = do({"do": "click", "at": [5000, 10]}); show("off-screen click refused", e and "outside" in t, t)
old = ed
c.call("shell", command="Get-Process notepad | Stop-Process"); time.sleep(0.5)
t, e = do({"do": "invoke", "id": old}, look=False); show("closed app gives stale_ref", e and "stale_ref" in t, t)

t, e = c.call("shell", command="Start-Process control 'folders'"); t, e = c.call("wait_for", query="Restore Defaults"); show("folder options opened", not e, t)
t, _ = c.call("look", full=True); m = re.search(r'(e\d+) checkbox "Show recently used files" (on|off)', t); show("checkbox state readable, no taskbar", bool(m) and "Task View" not in t, t)
if m:
    want = "off" if m[2] == "on" else "on"
    t, e = do({"do": "toggle", "id": m[1]}); show("checkbox toggles", re.search(rf"~ {m[1]} (focused )?{want}", t) is not None, t)
fo = re.search(r'(w\d+) "File Explorer Options"', c.call("window", op="list")[0])
r = [c.call("window", op=op, id=fo[1] if fo else "") for op in ("max", "restore", "min", "restore")]; show("maximize, minimize and restore", not any(e for _, e in r), str(r))
t, e = do({"do": "invoke", "id": ref("Cancel", "button")}); show("dialog cancelled", not e, t)

RUN = [{"do": "key", "keys": "win+r"}, {"do": "wait", "text": "Run"}]
t, e = do(*RUN, {"do": "paste", "text": "control folders"}, {"do": "wait", "text": "folders", "ms": 700}, {"do": "key", "keys": "enter"}); show("wait ignores the typed command, stops later steps", e and "did not appear" in t and "1 later steps not run" in t, t)
t, e = do({"do": "key", "keys": "enter"}, {"do": "wait", "text": "Restore Defaults"}); show("wait step sees the opened window", not e and "Restore Defaults" in t, t)
t, e = do({"do": "key", "keys": "esc"}, look=False); show("dialog closed", not e, t)
do(*RUN, look=False); t, e = do({"do": "set", "id": ref("Open:", "edit"), "value": "control folders"}, {"do": "key", "keys": "enter"}, {"do": "wait", "text": "Restore Defaults"}); show("set works in the Run box", not e and "Restore Defaults" in t, t)
do({"do": "key", "keys": "esc"}, look=False)

# A folder window to scroll, and an untitled window.
def window(pattern):
    for _ in range(40):
        t, _ = c.call("window", op="list"); m = re.search(pattern, t)
        if m: return m[1], t
        time.sleep(0.25)
    return None, t
c.call("shell", command=r"Start-Process explorer C:\Windows\System32"); w, t = window(r'(w\d+) "System32')
if w: c.call("window", op="focus", id=w); c.call("wait_for", query="Date modified"); t, _ = c.call("look", max=400, full=True)
row = re.search(r"(e\d+) listitem", t)
if not (w and row): show("folder opened", False, t)
else:
    t, e = do({"do": "scroll", "id": row[1]}); m = re.search(r"step 1 at ([\d.]+)%", t); show("scroll one page shows new rows", not e and m and re.search(r"e\d+ listitem", t), t)
    r = re.findall(r"(e\d+) listitem", c.call("look", full=True)[0]); t, e = do({"do": "scroll", "id": r[-1], "n": 50}, look=False); show("scroll back to the top", "at the top" in t, t)
    t, e = c.call("window", op="close", id=w); show("close says what is left", not e and t.startswith("closed; "), t)
FORM = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $b = New-Object Windows.Forms.Button; $b.Text = 'Only button'; $f.Controls.Add($b); [void]$f.ShowDialog()"
c.call("shell", command=f"Start-Process conhost -ArgumentList 'powershell -NoProfile -WindowStyle Hidden -EncodedCommand {base64.b64encode(FORM.encode('utf-16-le')).decode()}'")
w, t = window(r'(w\d+) "" .*untitled, from powershell'); show("untitled window listed with its program", bool(w), t); show("no other untitled windows listed", t.count("untitled") == 1, t)
if w:
    t, e = c.call("window", op="focus", id=w); show("focus shows the window", not e and "Only button" in t, t)
    t, e = c.call("window", op="close", id=w); show("untitled window closed", t.startswith("closed"), t)

t, e = c.call("shell", command="Get-Item C:\\nope"); show("shell error reported", "error:" in t, t)
t, e = c.call("shell", command="cmd /c exit 3"); show("exit code reported", "exit code 3" in t, t)
t, e = c.call("shell", command="Start-Sleep 20", timeout=2); show("shell timeout", e and "timeout" in t, t)
t, e = c.call("shell", command="1..5000 -join ','"); show("long output cut", "omitted" in t and len(t) < 4200, str(len(t)))
t, e = c.call("wait_for", query="zzz-not-there", timeout=1); show("wait_for timeout", e, t)
t, e = c.call("shell", command="[Environment]::Exit(1)"); show("script death detected", e and ("script_stopped" in t), t)
t, e = c.call("look", scope="desktop"); show("script restarts by itself", not e and "Start" in t, t)
t, e = c.call("session", op="reconnect"); show("reconnect", not e, t)
t, e = c.call("shell", command=f"Remove-Item {PATH}; Test-Path {PATH}"); show("cleanup", t == "False", t)
c.close(); print(f"{bad} failed, {time.time()-start:.0f}s"); sys.exit(bool(bad))
