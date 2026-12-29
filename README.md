# rdp-uia-mcp

An MCP server that lets an AI read and control a Windows desktop over RDP **as text**. Screenshots are optional and off by default.

```
win w4 "Untitled - Notepad" focused
e17 document "Text editor" ="hello" focused
e22 menuitem "File"
e27 button "Bold (Ctrl+B)" off
```

After the first look, only changes are sent.

## Why text

Many remote-control tools for AI rely on screenshots. That works, but every image costs many tokens, and the AI has to guess names, states and click positions from pixels. Windows already knows all of that: UI Automation, the interface screen readers use, gives exact names, values and states.

- **Exact:** the AI reads `checkbox "Wrap" on` instead of judging a picture, and presses an element by id instead of aiming at coordinates.
- **Small:** short lines, then only changes. Few tools with short descriptions, because every session pays for those too.
- **Few round trips:** one `act` call runs several steps, can wait for a window or text to appear, and reports the result.
- **Nothing to install:** RDP cannot provide the text (we tested: it carries only images), so a temporary script reads it, using only what Windows ships with.
- **Pixels as a fallback:** for drawn text there is OCR, and for the rest optional screenshots, only when the AI asks.

The price: it depends on applications exposing their interface, and it needs that script to be allowed to run. See [Limits](#limits). For measurements, see [Comparison](#comparison).

## What Windows needs

Remote Desktop turned on and an account allowed to use it. Nothing is installed.

RDP itself carries only images of the screen, so the server starts a temporary PowerShell script in the session to read the interface through Windows UI Automation. It comes from a folder shared over RDP, uses only what ships with Windows, and exits when the connection closes. See [docs/SPEC.md](docs/SPEC.md).

## Setup

1. Copy `config.example.toml` to `~/.config/rdp-uia-mcp/config.toml` and fill it in.
2. Put the password in `~/.config/rdp-uia-mcp/password`, then `chmod 600` it.
3. Register it with your MCP client, either way:

```sh
# program from the Releases page
claude mcp add windows -- rdp-uia-mcp

# Docker image (the second folder holds the audit log)
mkdir -p ~/.local/state/rdp-uia-mcp
claude mcp add windows -- docker run -i --rm -u "$(id -u):$(id -g)" \
  -v "$HOME/.config/rdp-uia-mcp:/home/app/.config/rdp-uia-mcp:ro" \
  -v "$HOME/.local/state/rdp-uia-mcp:/home/app/.local/state/rdp-uia-mcp" ghcr.io/crbrgit/rdp-uia-mcp
```

Windows usually has a self-signed certificate. The first connection is refused and prints its SHA-256: check it, then set `cert_sha256`.

## Usage

Ask your AI in plain words, for example: "Open Notepad on the Windows machine, write a short note and save it." It connects by itself on first use.

| Tool | Purpose |
|---|---|
| `look` | Read the active window, the desktop or one element. After the first look, only changes. Drawn text is added by OCR |
| `find` | Search elements by name, value or role |
| `act` | Run steps in order: press, set, toggle, select, scroll, paste, type, keys, mouse. Returns what changed |
| `wait_for` | Wait until something appears or is gone |
| `window` | List, focus, move, minimise, maximise, restore or close windows |
| `shell` | Run PowerShell in the session |
| `session` | Status, connect, reconnect, disconnect |
| `file` | Copy a file to or from Windows, only when turned on (see below) |
| `screenshot` | One image, only when turned on (see below) |

An `act` call, using ids from `look`:

```json
{"steps": [
  {"do": "set", "id": "e17", "value": "hello"},
  {"do": "key", "keys": "ctrl+s"}
]}
```

To open a program in one call, wait for its window or text instead of a fixed time:

```json
{"steps": [
  {"do": "key", "keys": "win+r"},
  {"do": "wait", "text": "Run"},
  {"do": "paste", "text": "notepad"},
  {"do": "key", "keys": "enter"},
  {"do": "wait", "text": "Notepad"}
]}
```

Options: `--config FILE` uses another configuration file, so you can register one server per Windows machine. `--version` prints the version. Set `RDP_MCP_LOG=debug` for logs on stderr.

## Drawn text (OCR)

Games, drawing areas and custom-drawn apps may have no readable text. When `look` finds almost no text in a window, or none in a web page, it adds what the OCR built into Windows recognizes. The AI can also ask for it with `ocr`, for drawn text next to ordinary text.

- It returns each line with its position, so the AI can `click` there. No image leaves Windows.
- When it runs by itself, it leaves out text already read normally, and later reports only changes.
- It can misread, mostly stylized text, accents and languages not installed in Windows. It does not see icons, colours or whether a box is ticked.
- It reads what is visible on screen, including anything covering the window. It cannot read protected screens.

## Copying files (optional)

To let the AI copy files both ways, choose a folder in `config.toml` and restart the MCP server:

```toml
[server]
files = "~/windows-transfer"
```

- The folder must exist. With Docker, mount it too and use its path inside the container.
- The AI names a file in that folder and a path on Windows. It never sees the contents, so a large file costs no more tokens than a small one.
- Only plain files directly in the folder can be copied: no subfolders and no links. Zip a folder first.
- Existing files are kept unless the AI asks to replace them. Each copy is checked with SHA-256.
- Windows sees one temporary copy at a time, never the folder itself.

## Screenshots (optional)

Protected screens cannot be read as text, and icons, pictures and colours are not text. It is tested with a drawing-only window, UAC prompts, the lock screen and the Ctrl+Alt+Del screen. For those, turn on the `screenshot` tool in `config.toml` and restart the MCP server:

```toml
[server]
images = true
```

- The AI asks for an image only when it needs one. `look` suggests it when OCR adds nothing. Nothing is sent automatically.
- With no arguments it returns the whole screen; `id` crops to an element or window, and `rect` to `[x, y, width, height]`. An image costs far more tokens than text, so cropping matters.
- The reply says where the image's top left corner is on screen, so the AI can `click` at a position it sees.
- It works even when the helper script is blocked, except for cropping by `id`.
- A window is captured as it appears on screen, including anything covering it. The mouse pointer is not drawn.
- Images go to your AI provider and can show anything on the screen. The audit log records the request, not the image.

When it is off, the tool is not listed and costs no tokens.

## Safety

- The AI gets the rights of the Windows account. Use a dedicated account, and a machine you can afford to break.
- `access = "desktop"` removes `shell`, but an AI with a keyboard can still open a terminal.
- Text on the remote screen can try to instruct the AI. Keep your client's tool approvals on for machines that matter.

## Limits

- UAC prompts, the lock screen and Ctrl+Alt+Del cannot be read as text or with OCR; the AI gets a clear error and needs [Screenshots](#screenshots-optional). Keys and clicks by position reach them. `session` `reconnect` unlocks Windows without giving the AI the password.
- Windows of programs running as admin, opened from a session without admin rights, have no readable text. OCR (added by itself), keys and clicks by position work.
- Apps that draw their own interface may expose little or no text; see [Drawn text](#drawn-text-ocr).
- Windows 10/11 allows one interactive session, so connecting takes over from a local user.
- `type` sends real keys, which some apps autocorrect or drop (Windows 11 Notepad does both). `set` and `paste` are exact.
- `paste` restores clipboard text afterwards, but not a copied image or file.

## Comparison

Against two other open source projects, [agent-rdp](https://github.com/thisnick/agent-rdp) 0.6.5 and [win-rdp-mcp](https://github.com/stubbedev/win-rdp-mcp) 0.3.5, on the same Windows 11 machine in December 2026, with rdp-uia-mcp 0.4.0.

### An AI working by itself

Each run is a new Claude Code session (Claude Opus 5.6) that has only one of the tools and knows nothing about this project. Medians of three runs:

| Task | | rdp-uia-mcp | agent-rdp | win-rdp-mcp |
|---|---|---|---|---|
| Write and save a note in Notepad, then read a checkbox in a settings dialog | Tokens | **44,000** | 119,000 | 177,000 |
| | Cost | **$0.07** | $0.24 | $0.24 |
| | Calls | **9** | 11 | 30 |
| | Time | **27 s** | 49 s | 31 s |
| Find a file's size in System32 | Tokens | **19,000** | 76,000 | 52,000 |
| | Cost | **$0.05** | $0.13 | $0.08 |
| | Calls | **2** | 6 | 4 |
| | Time | 14 s | 26 s | **7 s** |
| Press a drawn button on a web page and read the drawn result | Tokens | **28,000** | 62,000 | 57,000 |
| | Cost | **$0.04** | $0.14 | $0.09 |
| | Calls | **4** | 5 | 6 |
| | Time | 18 s | 16 s | **9 s** |
| Correct, checked on Windows | | 9/9 | 9/9 | 9/9 |

- All three are reliable here. The difference is cost, and win-rdp-mcp is faster on short tasks: ours spends about 7 s connecting and starting its script in each new session.
- Tokens are everything the model read, including Claude Code's own prompt and text read again from the cache on each turn. Cost is what Claude Code reports, and counts cached text at its lower price.
- All got the same prompts, which ask to use the desktop rather than a shell. The shell tools of the two MCP servers were turned off, and all their other tools were loaded from the start.
- agent-rdp is a command-line tool, so its sessions had a terminal limited to it and a few text filters, file reading for its screenshots, and its own guide. It was connected beforehand, so its times leave that out.

### The same steps, scripted

Tokens for each tool's cheapest working route we found, without an AI choosing the steps:

| Task | rdp-uia-mcp | agent-rdp | win-rdp-mcp |
|---|---|---|---|
| Write and save a note in Notepad | 490 | 930 | 1,160 |
| Change a checkbox in a settings dialog, check it, cancel | 390 | 2,100 | 1,090 |
| Find a file's size in System32 (4,587 items) | 130 | 220 | 2,570 |
| Press a drawn button on a web page and read the drawn result | 380 (OCR) | 460 (OCR) | 2,010 (images) |
| Tool descriptions or guide, once per session | 1,140 | 3,130 | 5,460 |
| **Total** | **2,530** | **6,840** | **12,280** |
| Calls | 9 | 17 | 21 |

- Medians of three runs with nearly identical counts. All three completed every task each time.
- Counted with the `o200k_base` tokenizer, and images as width × height / 750. Other models count differently, so trust the ratios more than the numbers.
- In win-rdp-mcp, typing directly into Notepad gave wrong characters on this machine, so the figure is for pasting.

We made both comparisons ourselves, on one machine, with few runs and tasks we chose.

## Building

With Docker only, on Linux:

```sh
docker build -t rdp-mcp-build -f docker/build.Dockerfile docker   # once
docker/cargo.sh build --release --locked
docker/cargo.sh test --locked
```

The program is `target/release/rdp-uia-mcp`. With your own Rust toolchain, install a C compiler and `cmake`, then run `cargo build --release --locked`.

To build the Docker image locally (use `arm64` instead of `amd64` on ARM):

```sh
mkdir -p dist/amd64 && cp target/release/rdp-uia-mcp dist/amd64/
CARGO=docker/cargo.sh docker/licenses.py dist/amd64/THIRD-PARTY-LICENSES.txt   # needs Python 3
docker build --build-arg TARGETARCH=amd64 -t rdp-uia-mcp .
```

Libraries are downloaded during the build at the versions in `Cargo.lock`; none are stored in this repository.

GitHub Actions builds and tests every push to `main` and every pull request. Pushing a tag such as `v0.1.0` also publishes the programs and the Docker image. Dependabot updates are merged by themselves once all checks pass, except updates to the workflow's own actions, which need a manual merge. These checks do not include a real RDP connection, so run `tests/scenario.py` before tagging a release.

### Tests

| Test | Checks | Needs |
|---|---|---|
| `docker/cargo.sh test --locked` | Text format, changes, key names, channel messages, image cropping, log redaction, size of the tool descriptions | Docker |
| `tests/helper.ps1` | The Windows script alone: reading, setting, toggling and pressing in a small test window, hidden passwords | Windows, no RDP |
| `tests/scenario.py` | The whole path: Notepad, menus, dialogs, exact text and accents, clipboard, `shell`, waiting, errors, restart of the script, reconnecting | A real Windows machine |
| `tests/ocr.py` | OCR on a drawn page, clicking at a returned position, protected and minimized windows | A real Windows machine |
| `tests/files.py` | Copying both ways, large and empty files, refused names, nothing left behind | A real Windows machine |
| `tests/screenshot.py` | Screenshots, cropping, clicking at an image position, the Ctrl+Alt+Del screen | A real Windows machine |

GitHub runs the first two on every change. The others use your configuration file (`files.py` and `screenshot.py` a temporary copy) and drive that machine, so use a disposable one with Notepad closed, and run them one at a time. Each takes about a minute or less:

```sh
tests/scenario.py target/release/rdp-uia-mcp
```

Tested so far on one Windows 11 machine (build 26100), with the ARM program and with the Intel/AMD Docker image under Rosetta. UAC prompts (Yes/No and password), the lock screen and an account without admin rights were tested by hand. Not tested yet: other Windows versions.

## License

MIT, see [LICENSE](LICENSE).

The program includes third-party libraries under permissive licences (MIT, Apache-2.0, BSD, ISC and similar). Their notices are generated at each build into `THIRD-PARTY-LICENSES.txt`, shipped with every download and in the Docker image under `/usr/share/doc/rdp-uia-mcp/`. The build fails if a library has a licence outside the list in `docker/licenses.py`.
