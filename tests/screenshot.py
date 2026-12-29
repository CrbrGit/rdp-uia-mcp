#!/usr/bin/env python3
"""Checks the optional screenshot tool against a disposable Windows host, using a copy of your configuration.

usage: screenshot.py [SERVER] [OUTPUT_FOLDER]     saves the images when a folder is given
Opens and closes a small painted window, a browser with a temporary profile and the Ctrl+Alt+Del screen.
"""
import base64, os, re, struct, sys, tempfile, time, zlib
from live import Client

server = sys.argv[1] if len(sys.argv) > 1 else "target/debug/rdp-uia-mcp"
out = sys.argv[2] if len(sys.argv) > 2 else None
bad = 0
def show(name, ok, detail=""):
    global bad; bad += not ok
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f"\n     {str(detail)[:600]!r}"), flush=True)

def decode(b):
    """PNG, 8-bit RGB, to (width, height, rows)."""
    w, h = struct.unpack(">II", b[16:24]); i, data = 8, b""
    while i < len(b):
        n = struct.unpack(">I", b[i:i+4])[0]
        if b[i+4:i+8] == b"IDAT": data += b[i+8:i+8+n]
        i += n + 12
    data, rows, prev = zlib.decompress(data), [], bytes(w * 3)
    for y in range(h):
        f, row = data[y*(w*3+1)], bytearray(data[y*(w*3+1)+1:(y+1)*(w*3+1)])
        for x in range(w * 3):
            a = row[x-3] if x > 2 else 0; u = prev[x]; c = prev[x-3] if x > 2 else 0
            if f == 1: p = a
            elif f == 2: p = u
            elif f == 3: p = (a + u) // 2
            elif f == 4: q = a + u - c; p = min((abs(q-a), 0, a), (abs(q-u), 1, u), (abs(q-c), 2, c))[2]
            else: p = 0
            row[x] = (row[x] + p) & 255
        rows.append(bytes(row)); prev = row
    return w, h, rows

def shot(c, name, **a):
    r = c.rpc("tools/call", {"name": "screenshot", "arguments": a}); t = r["content"][0]["text"]
    if r.get("isError"): return t, None
    b = base64.b64decode(r["content"][1]["data"])
    if out: open(os.path.join(out, name + ".png"), "wb").write(b)
    print(f"     {name}: {t} ({len(b)//1024} KB)"); return t, decode(b)

cfg = open(os.path.expanduser("~/.config/rdp-uia-mcp/config.toml")).read()
cfg = re.sub(r"(?m)^\s*images\s*=.*\n", "", cfg)
with tempfile.TemporaryDirectory() as d:
    def client(images):
        p = os.path.join(d, "config.toml")
        with open(os.open(p, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
            f.write(cfg if "[server]" in cfg else cfg + "\n[server]\n")
        if images: s = open(p).read().replace("[server]", "[server]\nimages = true", 1); open(p, "w").write(s)
        return Client([server, "--config", p])
    names = lambda c: [t["name"] for t in c.rpc("tools/list", {})["tools"]]
    c = client(False); t = names(c); r = c.call("screenshot"); c.close()
    show("off: not listed and refused", "screenshot" not in t and r[1] and "disabled" in r[0], (t, r))

    c = client(True); show("on: listed", "screenshot" in names(c))
    t, im = shot(c, "screen"); show("whole screen, not blank", im and len({r[i:i+3] for r in im[2][::20] for i in range(0, len(r), 60)}) > 5, t)
    form = ("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $f = New-Object Windows.Forms.Form; $f.Text = 'rdpmcp canvas'; $f.ClientSize = '300,200'; $f.StartPosition = 'Manual'; $f.Left = 200; $f.Top = 150; $f.TopMost = $true;"
            "$f.BackColor = 'Navy'; $f.Add_Paint({ $_.Graphics.FillRectangle([Drawing.Brushes]::Red, 200, 100, 60, 40) });"
            "$f.Add_MouseClick({ if ($_.X -ge 200 -and $_.X -lt 260 -and $_.Y -ge 100 -and $_.Y -lt 140) { $f.Text = 'rdpmcp hit' } else { $f.Text = 'rdpmcp missed' } }); $f.Add_Shown({ $f.Activate() }); [void]$f.ShowDialog()")
    e = base64.b64encode(form.encode("utf-16-le")).decode()
    c.call("shell", command=f"$box = Start-Process conhost -PassThru -ArgumentList 'powershell -NoProfile -WindowStyle Hidden -EncodedCommand {e}'")
    t, err = c.call("wait_for", query="rdpmcp canvas"); show("painted window opened", not err, t)
    w = re.search(r'(w\d+) "rdpmcp canvas"', c.call("window", op="list")[0])[1]
    t, _ = c.call("look", scope=w); show("look suggests a screenshot", "OCR found no more; try screenshot" in t, t)
    t, im = shot(c, "canvas", id=w); x0, y0 = map(int, re.search(r"\[(\d+),(\d+)\]", t).groups())
    red = [(x, y) for y, r in enumerate(im[2]) for x in range(im[0]) if r[x*3] > 200 and r[x*3+1] < 60 and r[x*3+2] < 60 and y > 40]
    show("crop shows the painted square", 2200 < len(red) < 2600, len(red))
    if red:
        x, y = red[len(red)//2]; c.call("act", steps=[{"do": "click", "at": [x0 + x, y0 + y]}], look=False)
        t, err = c.call("wait_for", query="rdpmcp hit", timeout=3); show("clicking at image position hits it", not err, t)
    t, im = shot(c, "region", rect=[210, 160, 80, 40]); show("region has the asked size", im and im[:2] == (80, 40), t)
    t, im = shot(c, "none", rect=[5000, 0, 10, 10]); show("off-screen area refused", im is None and "not on screen" in t, t)
    c.call("window", op="close", id=w); time.sleep(1)
    t, _ = c.call("shell", command="$box.HasExited"); show("painted window closed", t == "True", t)
    t, _ = c.call("look", scope="desktop"); show("no hint on ordinary screens", "screenshot" not in t, t)

    PAGE = "<title>rdpmcp page</title><body><canvas id=c width=600 height=300></canvas><iframe srcdoc=''></iframe><script>c.getContext('2d').fillText('drawn',40,60)</script>"
    for name, html, hint in [("drawn web page", PAGE, True), ("ordinary web page", PAGE + "<p>Hello there</p>", False)]:
        b = base64.b64encode(html.encode()).decode()
        c.call("shell", command=f"""$d = "$env:TEMP\\rdpmcp-page"; [void](mkdir $d -Force); [IO.File]::WriteAllBytes("$d\\p.html", [Convert]::FromBase64String('{b}'))
$x = 'chrome', 'msedge' | % {{ (Get-ItemProperty "HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\$_.exe" -ErrorAction SilentlyContinue).'(default)' }} | ? {{ $_ }} | select -First 1
Start-Process $x "--user-data-dir=$d\\u --no-first-run --no-default-browser-check --window-size=900,600 file:///$($d -replace '\\\\', '/')/p.html" """)
        m = None
        for _ in range(60):
            m = re.search(r'(w\d+) "rdpmcp page', c.call("window", op="list")[0])
            if m: break
            time.sleep(0.25)
        t = c.call("look", scope=m[1], full=True)[0] if m else "no window"
        show(f"{name}: page seen on the first look", "document \"rdpmcp page" in t and (hint or "Hello there" in t), t[-500:])
        show(f"{name}: {'OCR ran' if hint else 'no OCR'}", m and ("\nocr " in t or "OCR found no more; try screenshot" in t) == hint, t[-500:])
        if m: c.call("window", op="close", id=m[1]); time.sleep(2)
        t, _ = c.call("shell", command="Remove-Item -Recurse -Force $env:TEMP\\rdpmcp-page; Test-Path $env:TEMP\\rdpmcp-page"); show("  browser files removed", t == "False", t)

    # The Ctrl+Alt+Del screen is on the protected desktop, where the helper cannot see anything.
    before = shot(c, "before")[1]
    c.call("act", steps=[{"do": "key", "keys": "ctrl+alt+delete"}], look=False); time.sleep(2)
    t, im = shot(c, "protected"); diff = sum(a != b for a, b in zip(before[2], im[2])) if im else 0
    show("protected desktop visible in the image", diff > 400, (t, diff)); t, _ = c.call("look"); show("look suggests a screenshot there", "protected_screen" in t and "use screenshot" in t, t)
    c.call("act", steps=[{"do": "key", "keys": "esc"}], look=False); time.sleep(2)
    t, im = shot(c, "after"); diff = sum(a != b for a, b in zip(before[2], im[2])) if im else 999
    show("keyboard works there: esc returns to the desktop", diff < 100, (t, diff))
    c.close()
print(f"{bad} failed"); sys.exit(bool(bad))
