#!/usr/bin/env python3
"""Types the same mixed text several times into Notepad and compares what arrived, character by character."""
import json, sys, time
from live import Client
c = Client([sys.argv[2] if len(sys.argv) > 2 else "target/debug/rdp-uia-mcp"]); bad = 0
if c.call("shell", command="@(Get-Process notepad -ErrorAction SilentlyContinue).Count")[0] != "0": sys.exit("Notepad is already open on the host; close it first, this test ends Notepad")
MODE = sys.argv[4] if len(sys.argv) > 4 else "type"
P = r"$env:TEMP\rdpmcp-typing.txt"
c.call("shell", command=f"Set-Content {P} ''; Start-Process notepad {P}"); c.call("wait_for", query="Text editor")
ed = c.call("find", query="Text editor")[0].split()[0]
WORDS = "teh adn (a) wrod 'x' é b #c ça is it @d Of ü " * 3
for text in [WORDS] * int(sys.argv[3]) if len(sys.argv) > 3 else ["The Quick (brown) Fox_2 @ C:\\Temp ~| {x}=[1+2]; <A> \"B\"? #$%^&*!", "été à Noël: ça coûte 12 €, ligne 2 ü", "ünïcödé éééé ààà ßß 日本 😀 ok"] * (int(sys.argv[1]) if len(sys.argv) > 1 else 3):
    t = time.time()
    c.call("act", steps=[{"do": "set", "id": ed, "value": ""}, {"do": "focus", "id": ed}, {"do": MODE, "text": text}, {"do": "key", "keys": "ctrl+s"}], look=False)
    dt = time.time() - t; time.sleep(0.5)
    got = c.call("shell", command=f"([IO.File]::ReadAllText(\"{P}\").ToCharArray() | % {{ [int]$_ }}) -join ','")[0]
    u = text.encode("utf-16-le"); want = ",".join(str(u[i] | u[i+1] << 8) for i in range(0, len(u), 2))
    ok = got == want; bad += not ok
    n = globals().get("n", 0) + 1
    if not ok: print("PASS" if ok else "FAIL", f"{dt:.1f}s", text if ok else (text, "".join(chr(int(x)) for x in got.split(",") if x.isdigit()).encode("utf-16","surrogatepass").decode("utf-16","replace")))
print(f"{n - bad}/{n} exact"); c.call("shell", command=f"Get-Process notepad | Stop-Process; Remove-Item {P}"); c.close(); sys.exit(bool(bad))
