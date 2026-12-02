# RuChat — Client

Terminal chat client (TUI) for the [RuChat-Server](https://github.com/dnysaz/RuChat-Server).
Written in Rust + [ratatui](https://ratatui.rs).

## Features

- Room chat, create rooms, list rooms
- **Direct messages (DM)** to online users
- **Online users panel** (who is connected and which room they are in)
- Unread badges per room/DM, auto-scroll, manual scroll (PgUp/PgDn)
- Config stored at `~/.config/ruchat/config.json` (mode `0600`)
- Supports `ws://` and `wss://` (TLS, rustls). For a self-signed server TLS
  certificate, pin it with `--cert-fingerprint <SHA256_HEX>`.

## Install

Requires Rust 1.75+.

```bash
git clone https://github.com/dnysaz/RuChat-Client.git
cd RuChat-Client

# install to ~/.local/bin
./install.sh

# or just build
cargo build --release --locked   # binary: target/release/ruchat-client
```

## First run

```bash
ruchat-client
```

Because there is no configuration yet, the client asks for **4 things**:

1. **Server address** — e.g. `wss://127.0.0.1:9443` or `VPS_IP:9443`
2. **API key** — created by the server (see `--show-key` in RuChat-Server)
3. **Username** — your display name
4. **TLS certificate fingerprint** (SHA-256, hex) — the fingerprint of the
   server's certificate, printed by the server at startup (`--show-fingerprint`).
   Leave it empty only if the server uses a publicly trusted certificate.

After a successful authentication the configuration is saved and the TUI opens.
Later runs ask for nothing.

You can also skip the prompt:

```bash
ruchat-client --server wss://127.0.0.1:9443 --api-key <KEY> --username alice --cert-fingerprint <FINGERPRINT>
```

| Flag | Description |
|---|---|
| `-s, --server` | server address (`host:port`, `ws://…`, `wss://…/path`) |
| `-a, --api-key` | API key (overrides config) |
| `-u, --username` | display name (overrides config) |
| `-c, --config` | alternative config path |
| `--cert-fingerprint` | TLS certificate SHA-256 fingerprint to pin (empty = WebPki verification) |
| `--reset` | forget the stored API key and prompt again |

The config path can also be set with the `RUCHAT_CONFIG=/path/config.json` env var.

## Controls

| Key | Action |
|---|---|
| `Tab` | cycle focus: Input → Rooms → Users |
| `↑` `↓` (`j` `k` in panels) | select an item |
| `Enter` | open room / open DM / send message |
| `Esc` | clear input, return focus to Input |
| `PgUp` `PgDn` | scroll chat history |
| `Home` `End` | jump to top / bottom |
| `Ctrl+C` | quit |

## Commands (type in the input bar)

| Command | Action |
|---|---|
| `/create <name>` | create a new room (and join it) |
| `/join <name>` | join a room (name or ID, case-insensitive) |
| `/leave` | leave the current room |
| `/rooms` | reload the room list |
| `/who` | reload the online user list |
| `/dm <user>` | open the DM view with a user |
| `/msg <user> <text>` | send a DM directly |
| `/back` | close the active DM/room view |
| `/clear` | clear the history in the active view |
| `/config` | show the server and user in use |
| `/help` | list commands |
| `/quit` | quit |

## Behavior

- Messages you send to a room go to all room members, including yourself.
- DMs are routed through the server; the other user must be online.
- Messages arriving in a room/DM you are not viewing are marked `●n` in the panels.
- If the connection drops, the client shows an offline status; press `Ctrl+C` to quit
  and start it again.

## Test

```bash
cargo test --workspace
```

## Layout

```
shared/   protocol types + validation (identical to the server repo, kept in sync by PROTOCOL_VERSION)
client/   main.rs (connection/auth/event loop) · app.rs (state+input) · ui.rs (render) · config.rs
```
