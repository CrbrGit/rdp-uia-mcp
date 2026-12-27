#!/usr/bin/env python3
"""Same as typing.py, but into a plain WinForms text box, to separate transport losses from application losses."""
import sys, time
from live import Client
c = Client(["target/debug/rdp-uia-mcp"]); bad = n = 0
P = "$env:TEMP\\rdpmcp-box.txt"
S = ("Add-Type -AssemblyName System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.Text='rdpmcp box'; $f.TopMost=$true; $t=New-Object Windows.Forms.TextBox; $t.Width=250; $f.Controls.Add($t);"
     f"$t.Add_TextChanged({{[IO.File]::WriteAllText(\"{P}\",$t.Text)}}); $f.Add_Shown({{$f.Activate()}}); [void]$f.ShowDialog()")
c.call("shell", command=f"Set-Content $env:TEMP\\rdpmcp-box.ps1 @'\n{S}\n'@; $box = Start-Process conhost -PassThru -ArgumentList \"powershell -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File $env:TEMP\\rdpmcp-box.ps1\"")
print(c.call("wait_for", query="rdpmcp box")); t0 = time.time()
ed = c.call("find", query="", role="edit")[0].split()[0]
for text in ["The Quick (brown) Fox_2 @ C:\\Temp ~| {x}=[1+2]; <A> \"B\"? #$%^&*!", "été à Noël: ça coûte 12 €, ligne 2 ü", "ünïcödé éééé ààà ßß 日本 😀 ok"] * int(sys.argv[1]):
    r = c.call("act", steps=[{"do": "set", "id": ed, "value": ""}, {"do": "focus", "id": ed}, {"do": "type", "text": text}], look=False); time.sleep(0.2)
    if r[1]: print(r); break
    got = c.call("shell", command=f"([IO.File]::ReadAllText(\"{P}\").ToCharArray() | % {{ [int]$_ }}) -join ','")[0]
    u = text.encode("utf-16-le"); want = ",".join(str(u[i] | u[i+1] << 8) for i in range(0, len(u), 2)); n += 1
    if got != want: bad += 1; print("FAIL", text, got)
print(f"{n-bad}/{n} exact in {time.time()-t0:.0f}s")
w = c.call("window", op="list")[0]; [c.call("window", op="close", id=l.split()[0]) for l in w.splitlines() if "rdpmcp box" in l]
c.call("shell", command="Start-Sleep 1; Remove-Item $env:TEMP\\rdpmcp-box.*"); c.close(); sys.exit(bool(bad))
