# RDP text MCP server specification

Status: **draft 4**. Implemented and tested on one lab VM, except the parts listed under "Not built yet".

An MCP server that lets an AI see and control a Windows machine over RDP by reading **text**.

## 1. Rules

1. The AI reads text from Windows UI Automation. OCR, for drawn text only, runs when a window has almost no other text or when the AI asks. Images are off by default (`images = false`) and sent only when the AI asks.
2. Windows needs only Remote Desktop turned on. Nothing is installed or configured.
3. After the first look, only changes are reported.

## 2. Where the text comes from

RDP was tested first and sends only images of the screen (section 9). So the server runs a temporary script that asks Windows UI Automation what is on screen and returns exact text, control types and states.

### Temporary script

- Uses only what ships with Windows: PowerShell 5.1, .NET Framework, UI Automation.
- The server shares a folder over RDP (`\\tsclient\rdpmcp`), opens Win+R and runs the script from it with `-ExecutionPolicy Bypass`, which affects that process only.
- It talks to the server over the RDP virtual channel `RdpMcp::v1` and exits when the channel closes.
- It leaves no program files or persistence. Compiling its C# creates short-lived files in `%TEMP%`; Run history and event logs remain.
- If antivirus or policy blocks it, the server reports `script_blocked` and does not try to get around it. Mouse and keyboard still work.

## 3. Components

- **Server:** Linux, Rust, started by the AI client over stdio (`rmcp`, `ironrdp-client`, `ironrdp-rdpdr-native`).
- **Script:** PowerShell launcher plus C# 5 source, embedded in the server. No Windows binary.

## 4. Tools

Ids name an element (`e15`) or a window (`w3`). `?` marks an optional argument.

| Tool | Arguments | Returns |
|---|---|---|
| `session` | `op`: connect, disconnect, status, reconnect | State |
| `look` | `scope?`: omit for the active window, `desktop`, or an id; `full?`, `text?`, `ocr?`, `max?` (150) | Elements or changes; with `ocr`, recognized lines |
| `find` | `query`, `role?`, `scope?`, `max?` (20) | Matching elements |
| `act` | `steps[]`, `look?` (true) | Result per step, then changes |
| `wait_for` | `query`, `gone?`, `timeout?` (10 s) | Match or timeout |
| `window` | `op`: list, focus, move, min, max, restore, close; `id?`, `rect?` | Windows or result |
| `file` | `op`: to_windows, from_windows; `path` (Windows), `name?` (transfer folder), `replace?` | Where the copy is, and its size. Listed only when `files` is set |
| `shell` | `command`, `timeout?` (30 s), `max_chars?` (4000) | Exit code, output |
| `screenshot` | `id?` or `rect?` [x,y,width,height]; neither means the whole screen | One PNG at full size and its position on screen. Listed only when `images = true` |

`act` steps, stopping at the first failure:

- **By element:** `invoke`, `set`, `toggle`, `select`, `expand`, `collapse`, `focus`, `scroll` (`n` pages, negative is down, default -1; reports the position)
- **Raw RDP input, by id or position:** `click`, `double`, `right`, `drag`, `wheel`
- **Text at the cursor:** `paste` (exact, through the clipboard, whose text is restored) or `type` (real keys)
- **Other:** `key`, `wait` (a fixed time in `ms`, or until `text` appears in the active window, with `ms` as the limit, 10 s by default)

`wait` with `text` looks at window titles, names and row values. It ignores what input fields contain, such as the command in the Run dialog, and the desktop's icons. If the text does not appear, the step fails and later steps do not run.

Some applications autocorrect or drop fast keys, so exact text should use `set` or `paste`.

`invoke` falls back to a click at the element's centre and says so. Credentials are never tool arguments.

`look` with `ocr` captures the area inside Windows, enlarges it twice and reads it with `Windows.Media.Ocr`, in the user's Windows language. The capture stays in memory. Each line is `[x,y] text`, with the middle of the line on screen. The result is always complete, never changes only, and does not affect later looks.

The same OCR runs by itself when a window has fewer than three readable elements besides its title bar, or shows a web page without readable text (then only the page is read). Text already read normally is left out, and later looks report only changed lines.

To save calls, the first `look` also lists the other windows, `window` `focus` returns the window's content, and `window` `close` says whether it closed and what is still open.

`file` passes one file at a time through the shared folder, which is then a hidden, temporary folder inside the transfer folder. Names must be plain and links are refused. Both sides compare SHA-256, and a partial copy is never left under the final name. The limit is 10 minutes.

## 5. Text format

```
win w3 "Untitled - Notepad" focused
e12 menuitem "File"
e15 edit "Text editor" ="hello" focused
e19 checkbox "Wrap" on
```

Changes:

```
~ e15 ="hello world"
+ e41 button "Save"
- e19
```

- A window the AI comes back to is named again with only its changes. `full` repeats everything.
- Untitled windows are listed with their program, except invisible helpers: tiny, click-through, never active, or owned by another window.
- Ids follow the UI Automation RuntimeId and are never reused in a session. An old id returns `stale_ref`.
- Unnamed containers, off-screen items and duplicate labels are omitted. Values are cut at 200 characters.
- Password fields print `="***"`; their content is never read.

## 6. Channel protocol

- 4-byte little-endian length, then UTF-8 JSON, 4 MiB maximum.
- The script's first message carries the protocol version and a per-launch nonce.
- UI reads have a 5 s limit on their own thread. `shell` runs in one PowerShell runspace inside the script, so variables persist.
- If the script dies it is restarted on the next call, and all ids become stale.

Errors: `config`, `not_connected`, `cert_untrusted`, `script_blocked`, `script_stopped`, `stale_ref`, `unsupported`, `access_denied`, `protected_screen`, `timeout`, `disabled`, `failed`.

## 7. Configuration

`~/.config/rdp-uia-mcp/config.toml`, mode `0600` if it contains a password.

```toml
[target]
host = "192.0.2.10"
port = 3389
user = "labuser"
domain = ""
password_file = "~/.config/rdp-uia-mcp/password"   # or RDP_MCP_PASSWORD
cert_sha256 = ""      # pin for a self-signed certificate
width = 1280
height = 800

[server]
images = false        # true adds the screenshot tool
access = "full"       # "desktop" removes shell
files = ""            # a folder here adds the file tool
audit_log = "~/.local/state/rdp-uia-mcp/audit.jsonl"
```

## 8. Safety and limits

- `access = "desktop"` is not a sandbox: an AI with a keyboard can still open a terminal.
- The shared folder is per session and never exposes the home directory.
- The audit log records typed, pasted and set text by length only. `shell` commands are logged in full.
- With images enabled, the server keeps a copy of the screen in memory. It never writes it to disk, and the audit log records only the request.
- Screen text is untrusted input to the AI, and the MCP instructions say so.
- Apps that expose no UI tree, and admin windows seen from a non-admin session, give no text. `look` then adds OCR, and suggests `screenshot`, if enabled, when OCR adds nothing.
- UAC prompts, the lock screen and Ctrl+Alt+Del are on a protected desktop. Text, OCR, actions by id and `window` return `protected_screen`; `screenshot`, keys and clicks by position work.
- Windows 10/11 allows one interactive session, so connecting takes over from a local user.

## 9. Feasibility tests

1. Connect to the lab VM with drawing commands enabled, use Notepad and Explorer, and count each command type and any Unicode text.
2. If the text is usable, read it from RDP, and decide whether the script is still needed for control types and states.
3. If not, prove the script starts with default Defender settings, exchanges messages over the channel, and reads Notepad and a large Explorer folder within 5 s.

If neither works, the design returns for review.

### Results (2026-12-27, lab VM, Windows build 26100, Defender real-time protection on)

- **Text from RDP: no.** With drawing commands and glyph support enabled, typing in Notepad produced cached images only and 0 text commands. The default graphics channel also carried images. Decision: use the temporary script.
- **Script: works.** `helper/probe.ps1` started from the shared folder and was not blocked. It was ready in 0.8 to 1.7 s.
- **Channel: works.** Tested as an echo against FreeRDP, then in full with IronRDP.
- **Reading: works.** Notepad: 37 elements in about 60 ms. Explorer on System32 (4,577 items): 154 elements in 74 ms, as only loaded rows are exposed.
- **To handle:** controls with no type, and Explorer rows that repeat each file name (merge to one line per row).

## 10. Not built yet

`clipboard` as its own tool, and copying whole folders.
