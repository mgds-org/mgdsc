# mgdsc

Maxim Games Discord Server Core. The Rust core server of the Maxim Games Discord Server (mgds) ecosystem: it holds all information about the community (Minecraft servers, maps, mods) and serves it through an HTTP API. It does nothing else. Everything that shows this information, such as the website or a Discord bot, is a client of this API.

The server is built with [axum](https://github.com/tokio-rs/axum) and [tokio](https://tokio.rs/). The binary embeds a Minecraft map metadata example with Rust’s `include_bytes!` and restores it at startup whenever it is missing.

## Role in the mgds ecosystem

| Project | Role |
| --- | --- |
| **mgdsc** (this repository) | The core: the single source of truth, available only through the API |
| **mgdsw** | The website: a client for the mgdsc API |
| **mgds_minecraft_status** (in the future) | Discord bot: shows the information from the mgdsc API in a channel |
| **mgds_role_chooser** | Standalone role selection bot: does not depend on mgdsc |

The website and the bot never keep their own copy of the data. Both read it from mgdsc, so they cannot get out of sync.

## What problems does this server solve?

**Task one: keep one source of truth.** The domain, the game version and the mods of a Minecraft server are written in one place. The website page and the Discord message take them from the same answer of the API, and nobody has to update them twice.

**Task two: create a hub for conveniently distributing content created by members of the Discord server.** One place containing the current version of a map or build, along with a description, game version, and installation instructions. No need to search for a month-old link or resend the file again.

**Task three: take recurring work off the server members.** If a person no longer has to explain installation via screen sharing or look for a link in the chat history, the system is working.

## Requirements

- Rust with Cargo. The project uses the 2024 edition, so Rust **1.85 or newer** is required.
- Bash, only if you want to use `cleanup.sh`.

## Build and run

### GitHub Releases

After you publish a release or pre-release in GitHub, Actions builds the tagged commit and adds these archives to the release's **Assets** once all builds finish.

| Platform | x86-64 | ARM64 |
|---|---|---|
| Linux | `mgdsc-linux-x86_64.tar.gz` | `mgdsc-linux-arm64.tar.gz` |
| macOS | `mgdsc-macos-x86_64.tar.gz` | `mgdsc-macos-arm64.tar.gz` |
| Windows | `mgdsc-windows-x86_64.zip` | `mgdsc-windows-arm64.zip` |

Extract the archive and run `./mgdsc` on Linux or macOS, or `.\mgdsc.exe` in PowerShell on Windows. The Linux binaries are statically linked with musl. The release tag is embedded as the server version.

The tagged commit must contain `.github/workflows/release.yml`. This workflow requires releases that allow adding assets after publication.

### Build from source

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

On startup the server listens on `http://127.0.0.1:8080`, using the config embedded in the binary (`src/config/config.default.yaml`). To use another file, set `MGDSC_CONFIG` to its path; if the file does not exist, the embedded defaults are used again. The config sets the HTTP port and the content, shared and examples roots. The host is fixed to the loopback interface, so the server is meant to run behind a reverse proxy such as nginx.

The proxy is also required for static files and map archives. The core itself serves only `/api/v0/*`: any static files supplied by the operator are meant to be served by the proxy, and the map ZIP endpoint answers with an `X-Accel-Redirect` header that nginx turns into the file response without copying the archive through Rust.

Add these locations to the nginx `server` block. Point `alias` at the `minecraft_maps_zips/` subdirectory of the configured `resources.sharedBasePath`, and keep the trailing slash on both the URI prefix and the filesystem path.

```nginx
location /api/v0/ {
    proxy_pass http://127.0.0.1:8080;
}

location ^~ /_internal/minecraft-world-archives/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_worlds_zips/;
    disable_symlinks on from=$document_root;
    default_type application/zip;
}

location ^~ /_internal/minecraft-map-archives/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_maps_zips/;
    disable_symlinks on from=$document_root;
    default_type application/zip;
}
```

When moving the shared directory, update `resources.sharedBasePath` and the nginx `alias`. The public download URL stays the same.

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
| `GET /api/v0/shared/minecraft/worlds/list` | Slugs of published Minecraft worlds |
| `GET /api/v0/shared/minecraft/worlds/{slug}/yaml` | Public metadata of a published world |
| `GET /api/v0/shared/minecraft/worlds/{slug}/zip` | Download a published world archive via nginx |
| `GET /api/v0/status/minecraft/servers` | Statuses of all configured Minecraft servers, as a slug-to-object map |
| `GET /api/v0/status/minecraft/servers/list` | Object containing slugs of all configured Minecraft servers |
| `GET /api/v0/status/minecraft/servers/{slug}` | Status object for one configured server; an unknown slug returns a JSON `404` |

Minecraft server statuses are objects with a `status` field: `{"status":"unknown"}` (before the first check), `{"status":"online"}`, `{"status":"offline"}`, or `{"status":"shutdown"}`. `online` means the configured address accepted a TCP connection. The list response is `{"servers":["slug", ...]}`. Errors use `{"error":"not_found","message":"..."}` (with corresponding codes `bad_request`, `method_not_allowed`, or `internal_error`). A configured server with slug `list` cannot be fetched at `/api/v0/status/minecraft/servers/list`, because that path is reserved for the list route.

Clients (the website, bots) should take the base address of the API from their own configuration instead of hardcoding it.

## Versioning

The version is read from the `VERSION` file at build time by `build.rs`. To override it without editing the file, set `MGDSC_VERSION`:

```bash
MGDSC_VERSION=dev cargo build --release
```

The resulting version is exposed by `GET /api/v0/version` and is also recorded in the resource unpacking marker.

## Runtime data

All runtime files live in `data/`:

| Directory | Purpose |
| --- | --- |
| `data/content/` | Operator-owned content, including Minecraft map metadata |
| `data/shared/` | Operator-owned downloadable archives (for example, map zips) |
| `data/examples/` | Bundled Minecraft map metadata example and the resource unpacking version marker |

At startup, the server restores missing bundled files, including `data/examples/minecraft_maps/minecraft_map.example.yaml`, for the configured resource roots. It preserves existing files and operator edits and records the build version in `data/examples/`. The server creates the directory structure under `data/content/` and `data/shared/` for operator-supplied map metadata and archives.

Configured resource roots may point to physical directories through symbolic links. The three physical roots must be distinct and must not contain one another. Resource paths below those roots must use ordinary directories and files. Keep root and directory paths stable while the server and reverse proxy are using them.

To remove the runtime directory:

```bash
./cleanup.sh
```

The server recreates `data/` on the next start and extracts the bundled example again. Use `--keep-content` to preserve operator-owned files:

```bash
./cleanup.sh --keep-content   # keep data/content/ and data/shared/
./cleanup.sh --force          # no confirmation prompt
```
