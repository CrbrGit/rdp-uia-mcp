# rdp-uia-mcp

An MCP server that lets an AI read and control a Windows desktop over RDP **as text**, without screenshots.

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

## Tools

`session`, `look`, `find`, `act`, `wait_for`, `window`, `shell`

## Safety

- The AI gets the rights of the Windows account. Use a dedicated account, and a machine you can afford to break.
- `access = "desktop"` removes `shell`, but an AI with a keyboard can still open a terminal.
- Text on the remote screen can try to instruct the AI. Keep your client's tool approvals on for machines that matter.

## Limits

- Admin windows opened from a non-admin session, UAC prompts and the lock screen cannot be read.
- Apps that draw their own interface may expose little or no text.
- Windows 10/11 allows one interactive session, so connecting takes over from a local user.
- `type` sends real keys, which some apps autocorrect or drop (Windows 11 Notepad does both). `set` and `paste` are exact.
- `paste` restores clipboard text afterwards, but not a copied image or file.

## Development

`docker/cargo.sh build` and `docker/cargo.sh test` need only Docker. `tests/scenario.py` runs against a real, disposable Windows machine.

## License

MIT
