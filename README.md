# mgdsc

Maxim Games Discord Server Core. The Rust core server of the Maxim Games Discord Server (mgds) ecosystem: it holds all information about the community (Minecraft servers, maps, mods) and serves it through an HTTP API. It does nothing else. Everything that shows this information, such as the website or a Discord bot, is a client of this API.

The server is built with [axum](https://github.com/tokio-rs/axum) and [tokio](https://tokio.rs/). Static templates and examples are embedded into the binary with [rust-embed](https://github.com/pyrossh/rust-embed) and unpacked into `data/` on first start, so a single executable is enough to run the core.

## Role in the mgds ecosystem

| Project | Role |
| --- | --- |
| **mgdsc** (this repository) | The core: the single source of truth, available only through the API |
| **mgdsw** | The website: a client for the mgdsc API |
| **mgdsb_minecraft_status** (in the future) | Discord bot: shows the information from the mgdsc API in a channel |
| **mgdsb_role_chooser** | Standalone role selection bot: does not depend on mgdsc |

The website and the bot never keep their own copy of the data. Both read it from mgdsc, so they cannot get out of sync.

## What problems does this server solve?

**Task one: keep one source of truth.** The domain, the game version and the mods of a Minecraft server are written in one place. The website page and the Discord message take them from the same answer of the API, and nobody has to update them twice.

**Task two: create a hub for conveniently distributing content created by members of the Discord server.** One place containing the current version of a map or build, along with a description, game version, and installation instructions. No need to search for a month-old link or resend the file again.

**Task three: take recurring work off the server members.** If a person no longer has to explain installation via screen sharing or look for a link in the chat history, the system is working.

## Requirements

- Rust with Cargo. The project uses the 2024 edition, so Rust **1.85 or newer** is required.
- Bash, only if you want to use `cleanup.sh`.

## Build and run

Run the server in development mode:

```bash
cargo run
```

Build an optimized binary:

```bash
cargo build --release
```

The binary is written to `target/release/mgdsc` (or `target/debug/mgdsc` for a debug build). Start it with:

```bash
./target/release/mgdsc
```

On startup the server listens on `http://127.0.0.1:8080`, using the config embedded in the binary (`src/config/config.default.yaml`). To use another file, set `MGDSC_CONFIG` to its path; if the file does not exist, the embedded defaults are used again. The config sets the HTTP port and the static, content, shared and examples roots. The host is fixed to the loopback interface, so the server is meant to run behind a reverse proxy such as nginx.

The proxy is also required for static files and map archives. The core itself serves only `/api/v0/*`: templates and assets unpacked into `data/static/` are meant to be served by the proxy, and the map ZIP endpoint answers with an `X-Accel-Redirect` header that nginx turns into the file response without copying the archive through Rust.

## Discord bots

The core starts without a Discord bot when `discord_roles.guilds` is empty. To enable Discord role indexing, install one bot on every server listed in `discord_roles.guilds`. The core uses the same bot token to fetch roles from all configured servers at startup.

1. In the Discord Developer Portal, open **Installation** and enable **Guild Install**. Add the `bot` scope and leave **Permissions** empty (`permissions=0`). [Discord installation guide](https://docs.discord.com/developers/quick-start/getting-started#configuring-default-install-settings)
2. Install the bot on each configured server. Reading the role list requires neither **Manage Roles** nor **Administrator**. Leave **Privileged Gateway Intents** disabled for this bot. [Get Guild Roles](https://docs.discord.com/developers/resources/guild#get-guild-roles) · [Gateway Intents](https://docs.discord.com/developers/events/gateway#privileged-intents)
3. Copy [the default config](src/config/config.default.yaml) to a private file, point `MGDSC_CONFIG` to that file, and fill in `discord_roles`. Keep the file containing the real token out of version control.

```yaml
discord_roles:
  botToken: "your-discord-bot-token"
  guilds:
    mgds:
      guildId: "123456789012345678"
      categories:
        games:
          method: prefix
          prefix: "Game: "
```

## Minecraft server emulator

`minecraft_server_emulator.rs` is a small standalone TCP emulator for local development.
Use for check/tests `minecraft_server_checker`.

Compile and run it directly with `rustc`:

```bash
rustc minecraft_server_emulator.rs -o minecraft_server_emulator
./minecraft_server_emulator 25565
```

The port must be a number from `0` to `65535`. Port `0` lets the operating system choose an available port; the emulator prints the address it bound to.

## API

All data is served by the API, which is versioned: the current version is `v0`, under `/api/v0`.

| Endpoint | Purpose |
| --- | --- |
| `GET /api/v0/health` | Liveness check, returns `{"health":"ok"}` |
| `GET /api/v0/status` | Same with Health but `{"status": "ok"}` |
| `GET /api/v0/version` | Reports the running version of the server |
| `GET /api/v0/shared/minecraft/maps/list` | Slugs of all published Minecraft maps |
| `GET /api/v0/shared/minecraft/maps/{slug}/yaml` | Public metadata of a published map |
| `GET /api/v0/shared/minecraft/maps/{slug}/zip` | `X-Accel-Redirect` response for a published map archive |
| `GET /api/v0/status/minecraft/servers` | Statuses of all configured Minecraft servers, as a slug-to-object map |
| `GET /api/v0/status/minecraft/servers/list` | Object containing slugs of all configured Minecraft servers |
| `GET /api/v0/status/minecraft/servers/{slug}` | Status object for one configured server; an unknown slug returns a JSON `404` |

Minecraft server statuses are objects with a `status` field: `{"status":"unknown"}` (before the first check), `{"status":"online"}`, `{"status":"offline"}`, or `{"status":"shutdown"}`. The list response is `{"servers":["slug", ...]}`. Errors use `{"error":"not_found","message":"..."}` (with corresponding codes `bad_request`, `method_not_allowed`, or `internal_error`). A configured server with slug `list` cannot be fetched at `/api/v0/status/minecraft/servers/list`, because that path is reserved for the list route.

Clients (the website, bots) should take the base address of the API from their own configuration instead of hardcoding it.

## Versioning

The version is read from the `VERSION` file at build time by `build.rs`. To override it without editing the file, set `MGDSC_VERSION`:

```bash
MGDSC_VERSION=dev cargo build --release
```

The resulting version is exposed by `GET /api/v0/version` and is also used to decide whether packaged resources need to be unpacked again.

## Runtime data

All runtime files live in `data/`:

| Directory | Purpose |
| --- | --- |
| `data/static/` | Unpacked templates and static assets, meant to be served by the reverse proxy |
| `data/content/` | Operator-owned content, including Minecraft map metadata |
| `data/shared/` | Operator-owned downloadable archives (for example, map zips) |
| `data/examples/` | Unpacked examples to copy from |

`data/static/` and `data/examples/` are populated from the resources embedded in the binary on first start. When the build version changes, the unpacker runs again and adds files that are new in that version, but it never overwrites files that already exist on disk, so local edits survive an upgrade. `data/content/` and `data/shared/` are created as empty directories and never populated automatically: their contents belong to the operator.

To remove the runtime directory:

```bash
./cleanup.sh
```

The server recreates `data/` on the next start and unpacks the packaged templates and examples again. Use `--keep-content` to preserve operator-owned files:

```bash
./cleanup.sh --keep-content   # keep data/content/ and data/shared/
./cleanup.sh --force          # no confirmation prompt
```
