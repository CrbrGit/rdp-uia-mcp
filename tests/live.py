#!/usr/bin/env python3
"""Drives the MCP server over stdio against a real Windows host.

usage: live.py [--server PATH] CALL...   where CALL is  tool  or  tool={"json":"args"}
"""
import json, subprocess, sys, time

class Client:
    def __init__(self, cmd):
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.n = 0
        self.rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    def send(self, m):
        self.p.stdin.write(json.dumps(m) + "\n"); self.p.stdin.flush()
    def rpc(self, method, params):
        self.n += 1
        self.send({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params})
        while True:
            line = self.p.stdout.readline()
            if not line: raise SystemExit("server exited")
            m = json.loads(line)
            if m.get("id") == self.n:
                if "error" in m: raise SystemExit(m["error"])
                return m["result"]
    def call(self, tool, **args):
        r = self.rpc("tools/call", {"name": tool, "arguments": args})
        return r["content"][0]["text"], bool(r.get("isError"))
    def close(self):
        self.p.stdin.close(); self.p.wait(10)

if __name__ == "__main__":
    a = sys.argv[1:]; server = "target/debug/rdp-uia-mcp"
    if a[:1] == ["--server"]: server, a = a[1], a[2:]
    c = Client([server])
    for x in a:
        tool, _, js = x.partition("=")
        t = time.time(); text, err = c.call(tool, **(json.loads(js) if js else {}))
        print(f"### {x[:150]}  [{time.time()-t:.1f}s{' ERROR' if err else ''}, {len(text)} chars]\n{text}")
    c.close()
