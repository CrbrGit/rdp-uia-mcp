#!/usr/bin/env python3
"""Checks look with ocr against a disposable Windows host: a drawing-only page in a browser with a temporary profile.

usage: ocr.py [SERVER]
"""
import base64, random, re, sys, time
from live import Client

c = Client([sys.argv[1] if len(sys.argv) > 1 else "target/debug/rdp-uia-mcp"]); bad = 0
def show(name, ok, detail=""):
    global bad; bad += not ok
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f"\n     {str(detail)[:600]!r}"), flush=True)
def at(text, line):
    m = re.search(rf"\[(-?\d+),(-?\d+)\] .*{line}", text); return [int(m[1]), int(m[2])] if m else None

code = str(random.randint(1000, 9999))
PAGE = f"""<title>rdpmcp ocr</title><body style='margin:0'><canvas id=c width=800 height=400></canvas><script>
var x=c.getContext('2d');x.font='28px sans-serif';x.fillText('Press the button to see the code',40,60);x.font='13px sans-serif';x.fillText('Small print: closed on Monday',40,100);
x.font='28px sans-serif';x.fillStyle='#285';x.fillRect(300,200,220,70);x.fillStyle='#fff';x.fillText('Show code',345,245);
c.onclick=e=>{{if(e.offsetX>300&&e.offsetX<520&&e.offsetY>200&&e.offsetY<270){{x.fillStyle='#000';x.fillText('Code: {code}',40,350)}}}}</script>"""
b = base64.b64encode(PAGE.encode()).decode()
c.call("shell", command=f"""$d = "$env:TEMP\\rdpmcp-ocr"; [void](mkdir $d -Force); [IO.File]::WriteAllBytes("$d\\p.html", [Convert]::FromBase64String('{b}'))
$x = 'chrome', 'msedge' | % {{ (Get-ItemProperty "HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\$_.exe" -ErrorAction SilentlyContinue).'(default)' }} | ? {{ $_ }} | select -First 1
Start-Process $x "--user-data-dir=$d\\u --no-first-run --no-default-browser-check --window-size=900,600 file:///$($d -replace '\\\\', '/')/p.html" """)
m = None
for _ in range(60):
    m = re.search(r'(w\d+) "rdpmcp ocr', c.call("window", op="list")[0])
    if m: break
    time.sleep(0.25)
if not m: show("page opened", False); c.close(); sys.exit(1)
w = m[1]; start = time.time(); t, _ = c.call("window", op="focus", id=w); doc = re.search(r'(e\d+) document "rdpmcp ocr', t)
print(f"     {time.time() - start:.1f} s for the first automatic OCR")
show("drawn text added by itself, without the browser's own", "Press the button" in t and "Address" not in t.split("ocr ")[-1], t[-400:])
t, _ = c.call("look", scope=w); show("not repeated when nothing changed", "ocr no changes" in t and "Press the button" not in t, t)
start = time.time(); t, err = c.call("look", ocr=True); took = time.time() - start
print(f"     {took:.1f} s, {len(t)} characters")
show("active window: reads large and small print", not err and "Press the button" in t and "closed on Monday" in t, t)
p = at(t, "Show code"); show("button found", p, t)
if p: t, _ = c.call("act", steps=[{"do": "click", "at": p}, {"do": "wait", "ms": 400}]); show("act reports only the newly drawn text", code in t and "Press the button" not in t, t)
t, _ = c.call("look", ocr=True, scope=doc[1] if doc else w); show("clicking the given position works; code read from the page alone", code in t and "p.html" not in t, t)
t, _ = c.call("look", ocr=True, max=1); show("max respected", t.count("\n") == 2 and "more" in t, t)
t, err = c.call("look", ocr=True, scope="desktop"); show("whole screen", not err and "Show code" in t, t)
t, _ = c.call("look", scope=w); show("ordinary look still reports only changes", "changes" in t, t)
c.call("window", op="min", id=w); time.sleep(0.5)
t, err = c.call("look", ocr=True, scope=w); show("minimized window refused", err and "minimized" in t, t)
t, err = c.call("look", ocr=True, scope="e999999"); show("unknown id refused", err and "stale_ref" in t, t)
c.call("act", steps=[{"do": "key", "keys": "ctrl+alt+delete"}], look=False); time.sleep(2)
t, err = c.call("look", ocr=True); show("protected screen: clear error, not wrong text", err and "protected_screen" in t, t)
t, err = c.call("look", ocr=True, scope="desktop"); show("protected screen: same for the whole screen", err and "protected_screen" in t, t); print("     " + t)
c.call("act", steps=[{"do": "key", "keys": "esc"}], look=False); time.sleep(1.5)
t, err = c.call("look", ocr=True, scope="desktop"); show("works again afterwards", not err, t)
c.call("window", op="close", id=w); time.sleep(2)
t, _ = c.call("shell", command="Remove-Item -Recurse -Force $env:TEMP\\rdpmcp-ocr; Test-Path $env:TEMP\\rdpmcp-ocr"); show("browser files removed", t == "False", t)
c.close(); print(f"{bad} failed"); sys.exit(bool(bad))
