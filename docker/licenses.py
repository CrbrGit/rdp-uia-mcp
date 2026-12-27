#!/usr/bin/env python3
"""Writes the licence notices of every library linked into the program.

usage: licenses.py OUTPUT      (CARGO=docker/cargo.sh to use the build container)
Fails if a library has a licence that is not in ALLOWED.
"""
import json, os, re, subprocess, sys

ALLOWED = {"MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unlicense", "0BSD", "BSL-1.0", "CC0-1.0"}
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CARGO = os.environ.get("CARGO", "cargo")

def cargo(*a):
    return subprocess.run([CARGO, *a], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout

def files(d):
    for base, dirs, names in os.walk(d):
        dirs.sort()
        for n in sorted(names):
            if re.match(r"(licen[sc]e|copying|copyright|notice|unlicense)", n, re.I) and not re.search(r"\.(rs|py|go|c|h|toml|json)$", n):
                yield os.path.join(base, n)

used = {tuple(l.split()[:2]) for l in cargo("tree", "--locked", "-e", "normal", "--prefix", "none", "--format", "{p}").splitlines() if l.strip()}
index, texts, bare, bad, apache = [], {}, [], [], None
for p in sorted(json.loads(cargo("metadata", "--format-version", "1", "--locked"))["packages"], key=lambda p: (p["name"], p["version"])):
    if (p["name"], "v" + p["version"]) not in used or p["source"] is None:
        continue
    name, lic = f"{p['name']} {p['version']}", p["license"] or ""
    ids = set(re.findall(r"[A-Za-z0-9.\-]+", lic)) - {"OR", "AND", "WITH"}
    if not ids or not ids <= ALLOWED:
        bad.append(f"{name}: {lic or 'no licence given'}")
    index.append(f"{name} | {lic} | {p['repository'] or ''}")
    d = os.path.dirname(p["manifest_path"])
    if not os.path.isdir(d):  # path as seen inside the build container
        d = ROOT + d.removeprefix("/work")
    found = False
    for f in files(d):
        t = open(f, encoding="utf-8", errors="replace").read().strip()
        if t:
            found = True
            who = texts.setdefault(re.sub(r"\s+", " ", t), (t, []))[1]
            if name not in who: who.append(name)
            if apache is None and "Apache License" in t[:200] and "END OF TERMS AND CONDITIONS" in t: apache = re.sub(r"\s+", " ", t)
    if not found:
        bare.append(name)
        if "Apache-2.0" not in ids: bad.append(f"{name}: no licence text included")
if bad or not index or apache is None:
    sys.exit("licence check failed:\n" + "\n".join(bad or ["no libraries or no Apache-2.0 text found"]))
# These offer Apache-2.0 but ship no text; so does the Rust standard library, which is linked in too.
texts[apache][1].extend(bare + ["Rust standard library"])
with open(sys.argv[1], "w", encoding="utf-8") as o:
    o.write("rdp-uia-mcp includes the following third-party libraries.\n\n" + "\n".join(index) + "\nRust standard library | MIT OR Apache-2.0 | https://github.com/rust-lang/rust\n")
    for t, who in texts.values():
        o.write("\n" + "=" * 80 + "\nApplies to: " + ", ".join(who) + "\n\n" + t + "\n")
print(f"{len(index)} libraries, {len(texts)} licence texts, {len(bare)} without their own text")
