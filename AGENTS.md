# Notes for AI coding agents

MCP server that reads and controls a Windows desktop over RDP as text. `README.md` covers use and building; `docs/SPEC.md` covers the design, text format, channel protocol and error codes. Keep both in step with the code.

## Layout

- `src/mcp.rs` tools and schemas; `src/rdp.rs` RDP session, input and the channel to the helper; `src/ui.rs` text rendering and changes; `src/keys.rs` key names; `src/screen.rs` screen copy and PNG, used only with `images = true`; `src/config.rs` settings.
- `helper/helper.ps1` and `helper/helper.cs` run inside the Windows session and are embedded in the program. `helper/probe.ps1` is the original feasibility test, not used by the server.

## Commands

```sh
docker build -t rdp-mcp-build -f docker/build.Dockerfile docker   # once
docker/cargo.sh build --locked
docker/cargo.sh test --locked
tests/ocr.py               # live checks of OCR
tests/files.py             # live checks of the file tool
tests/screenshot.py        # live checks of the screenshot tool
tests/scenario.py          # live checks, about 40 s; needs a configured, disposable Windows machine
```

GitHub runs the unit tests, `tests/helper.ps1` on Windows, and the Docker image build. It never makes a real RDP connection, so run `tests/scenario.py` after changing `src/rdp.rs`, `helper/` or an `ironrdp` version, and before tagging. Only one session can use the Windows machine at a time, so never run live tests in parallel.

## Rules

- Nothing gets installed on Windows: the helper uses only what ships with it (PowerShell 5.1, .NET Framework) and leaves no program or startup entry.
- The AI reads text from UI Automation. OCR is only for drawn text: by itself when a window has almost no other text, or when the AI asks (`look` with `ocr`), using what ships with Windows. The `screenshot` tool is off by default, and no image is ever sent without the AI asking.
- If antivirus or policy blocks the helper, report `script_blocked`. Never work around it.
- Tokens matter: keep tool schemas and output short. A unit test limits the schema size.
- Windows must never reach the transfer folder itself, only the one temporary copy.
- Never commit credentials, host details, libraries or build output. Tests must close only what they opened.
- Do not copy code from `win-rdp-mcp` (GPL-3.0). Libraries must have a licence listed in `docker/licenses.py`.

## Things that are easy to get wrong

- RDP sends images of the screen, never text. This was tested; the helper is needed.
- `helper.cs` is compiled by the C# 5 compiler in Windows: no newer syntax.
- stdout carries MCP. Logs go to stderr.
- Windows 11 Notepad autocorrects and sometimes drops typed keys. Use `set` or `paste` for exact text.
- Clipboard access needs an STA thread, both in the helper and in the `shell` runspace.
- `ironrdp-*` crates are pinned to exact versions that work together. Update them as a group.
- The helper is started by typing into Win+R, so changes to typing can stop it from starting.
- Chrome, Edge and apps built on them expose page content only a moment after they are first asked, so the helper waits once per window.
- Ctrl+Alt+Del is sent as `ctrl+alt+delete`; `ctrl+alt+end` is a shortcut of Microsoft's client only.

## Releases

Pushing a `v*` tag publishes the programs and the Docker image. Match the tag to `version` in `Cargo.toml`.
