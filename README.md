# rdp-uia-mcp

An MCP server that lets an AI read and control a Windows desktop over RDP **as text**. Screenshots are optional and off by default.

```
win w4 "Untitled - Notepad" focused
e17 document "Text editor" ="hello" focused
e22 menuitem "File"
e27 button "Bold (Ctrl+B)" off
```

After the first look, only changes are sent.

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
| `look` | Read the active window, the desktop or one element. After the first look, only changes. With `ocr`, recognize drawn text |
| `find` | Search elements by name, value or role |
| `act` | Run steps in order: press, set, toggle, select, paste, type, keys, mouse. Returns what changed |
| `wait_for` | Wait until something appears or is gone |
| `window` | List, focus, move, minimise, maximise, restore or close windows |
| `shell` | Run PowerShell in the session |
| `session` | Status, connect, reconnect, disconnect |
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

Games, drawing areas and custom-drawn apps may have no readable text. For those, the AI can call `look` with `ocr`, which uses the OCR built into Windows. When `look` finds almost no text in a window, or none in a web page, it suggests it.

- It returns each line with its position, so the AI can `click` there. No image leaves Windows.
- It can misread, mostly stylized text, accents and languages not installed in Windows. It does not see icons, colours or whether a box is ticked.
- It reads what is visible on screen, including anything covering the window. It cannot read protected screens.

## Screenshots (optional)

Protected screens cannot be read as text, and icons, pictures and colours are not text. It is tested with a drawing-only window and the Ctrl+Alt+Del screen; UAC prompts and the lock screen should work the same way but are not tested yet. For those, turn on the `screenshot` tool in `config.toml` and restart the MCP server:

```toml
[server]
images = true
```

- The AI asks for an image only when it needs one. `look` suggests it along with OCR. Nothing is sent automatically.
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

- Admin windows opened from a non-admin session, UAC prompts and the lock screen cannot be read as text.
- Apps that draw their own interface may expose little or no text; see [Drawn text](#drawn-text-ocr).
- Windows 10/11 allows one interactive session, so connecting takes over from a local user.
- `type` sends real keys, which some apps autocorrect or drop (Windows 11 Notepad does both). `set` and `paste` are exact.
- `paste` restores clipboard text afterwards, but not a copied image or file.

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

### Tests against a real Windows machine

`tests/scenario.py` uses your configuration file and drives that machine: use a disposable one, with Notepad closed. `tests/ocr.py` does the same for OCR, and `tests/screenshot.py` for screenshots, with a temporary copy of your configuration. `tests/helper.ps1` checks the Windows script alone and runs on Windows without RDP.

## License

MIT, see [LICENSE](LICENSE).

The program includes third-party libraries under permissive licences (MIT, Apache-2.0, BSD, ISC and similar). Their notices are generated at each build into `THIRD-PARTY-LICENSES.txt`, shipped with every download and in the Docker image under `/usr/share/doc/rdp-uia-mcp/`. The build fails if a library has a licence outside the list in `docker/licenses.py`.
