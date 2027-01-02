# mgdsc

Maxim Games Discord Server Core. The Rust core server of the Maxim Games Discord Server (mgds) ecosystem: it holds all information about the community (Minecraft servers, maps, mods) and serves it through an HTTP API. It does nothing else. Everything that shows this information, such as the website or a Discord bot, is a client of this API.

The server is built with [axum](https://github.com/tokio-rs/axum) and [tokio](https://tokio.rs/). The binary embeds the bundled metadata examples (maps, worlds and instructions) with Rust’s `include_bytes!` and restores them at startup whenever they are missing.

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

The proxy is also required for static files, Minecraft archives, and preview images. The core itself serves only `/api/v0/*`: any static files supplied by the operator are meant to be served by the proxy, and the ZIP and preview endpoints answer with an `X-Accel-Redirect` header that nginx turns into the file response without copying the archive through Rust.

Add these locations to the nginx `server` block. Point each `alias` at the corresponding subdirectory of the configured `resources.sharedBasePath`, and keep the trailing slash on both the URI prefix and the filesystem path.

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

location ^~ /_internal/minecraft-map-previews/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_maps_previews/;
    disable_symlinks on from=$document_root;
    default_type image/webp;
}

location ^~ /_internal/minecraft-server-previews/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_servers_previews/;
    disable_symlinks on from=$document_root;
    default_type image/webp;
}

location ^~ /_internal/minecraft-world-previews/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_worlds_previews/;
    disable_symlinks on from=$document_root;
    default_type image/webp;
}

location ^~ /_internal/minecraft-screenshots/ {
    internal;
    alias /srv/mgdsc/data/shared/minecraft_screenshots/;
    disable_symlinks on from=$document_root;
    default_type image/png;
}
```

When moving the shared directory, update `resources.sharedBasePath` and the nginx `alias`. The public download URL stays the same.

Place preview images at `minecraft_maps_previews/<slug>.webp` or `minecraft_worlds_previews/<slug>.webp` inside the shared root. The corresponding `/preview` endpoint returns an `X-Accel-Redirect` with `Content-Type: image/webp` for a published object, or 404 if the object or image is unavailable. A map's `preview` metadata flag does not prevent access to its image.

Screenshot metadata lives in `data/content/minecraft_screenshots/<slug>.yaml`, while the original screenshot files live in `data/shared/minecraft_screenshots/` and are served by nginx through the internal `/_internal/minecraft-screenshots/` location.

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

All data is served by the API, which is versioned: the current version is `v0`, under `/api/v0`. Every endpoint answers JSON and supports only `GET`; any other method on a known route returns `405`.

> **Note:** there is no dedicated documentation repository yet, so this README is the canonical REST API documentation. It is kept in sync with the handlers in `src/http/handles/`; update it whenever an endpoint changes.

### Conventions

- Responses use the `application/json` content type.
- Path parameters such as `{slug}`, `{guild_name}` and `{category_name}` are URL-encoded by the client.
- Errors always use the same object:

  ```json
  { "error": "not_found", "message": "map 'example-map' not found" }
  ```

  | HTTP status | `error` | When |
  | --- | --- | --- |
  | `400` | `bad_request` | Malformed request (for example, an invalid path) |
  | `404` | `not_found` | Unknown route, unresolvable slug, or unpublished content |
  | `405` | `method_not_allowed` | Method other than `GET` on a known route |
  | `500` | `internal_error` | Corrupt metadata or an unexpected server failure |

- `release_date` is an ISO-8601 date (`yyyy-MM-dd`).
- `zip_sha256` is the SHA-256 checksum of the archive as 64 lowercase hex characters.

### Endpoint overview

| Method | Endpoint | Purpose |
| --- | --- | --- |
| `GET` | `/api/v0/health` | Liveness check |
| `GET` | `/api/v0/status` | Simple readiness check |
| `GET` | `/api/v0/version` | Running server version |
| `GET` | `/api/v0/shared/minecraft/maps/list` | Slugs of all published Minecraft maps |
| `GET` | `/api/v0/shared/minecraft/maps/{slug}/yaml` | Public metadata of a published map |
| `GET` | `/api/v0/shared/minecraft/maps/{slug}/preview` | WebP preview for a published map |
| `GET` | `/api/v0/shared/minecraft/maps/{slug}/zip` | `X-Accel-Redirect` response for a published map archive |
| `GET` | `/api/v0/shared/minecraft/worlds/list` | Slugs of all published Minecraft worlds |
| `GET` | `/api/v0/shared/minecraft/worlds/{slug}/yaml` | Public metadata of a published world |
| `GET` | `/api/v0/shared/minecraft/worlds/{slug}/preview` | WebP preview for a published world |
| `GET` | `/api/v0/shared/minecraft/worlds/{slug}/zip` | `X-Accel-Redirect` response for a published world archive |
| `GET` | `/api/v0/shared/minecraft/screenshots/list` | Slugs of all Minecraft screenshots |
| `GET` | `/api/v0/shared/minecraft/screenshots/{slug}/yaml` | Public metadata of a screenshot |
| `GET` | `/api/v0/shared/minecraft/screenshots/{slug}/png` | `X-Accel-Redirect` response for the original PNG screenshot |
| `GET` | `/api/v0/shared/instructions/list` | Slugs of all instructions |
| `GET` | `/api/v0/shared/instructions/{slug}/yaml` | Public metadata of an instruction |
| `GET` | `/api/v0/shared/instructions/{slug}/markdown` | Markdown body of an instruction |
| `GET` | `/api/v0/shared/minecraft/servers/{slug}/yaml` | Public server metadata as JSON |
| `GET` | `/api/v0/shared/minecraft/servers/{slug}/preview` | WebP preview served by nginx |
| `GET` | `/api/v0/shared/minecraft/servers/status` | Statuses of all published Minecraft servers, including game version and player counts for servers answering Server List Ping |
| `GET` | `/api/v0/shared/minecraft/servers/list` | Object containing the slugs of published Minecraft servers |
| `GET` | `/api/v0/shared/minecraft/servers/{slug}/status` | Status object for one configured server |
| `GET` | `/api/v0/discord/roles/guilds` | Names of the guilds known to the Discord roles service |
| `GET` | `/api/v0/discord/roles/guilds/{guild_name}/categories` | Role category names of one guild |
| `GET` | `/api/v0/discord/roles/guilds/{guild_name}/categories/{category_name}/roles` | Roles of one category in one guild |

The Discord endpoints are registered only when `discord_roles.guilds` is non-empty and a `botToken` is configured; otherwise they return `404 not_found`. See the config example in `src/config/config.default.yaml`.

### Utility endpoints

| Endpoint | Response |
| --- | --- |
| `GET /api/v0/health` | `{"health":"ok"}` |
| `GET /api/v0/status` | `{"status":"ok"}` |
| `GET /api/v0/version` | `{"version":"<build version>"}` |

`health` and `status` are plain liveness checks. The version comes from the `VERSION` file or `MGDSC_VERSION` at build time (see [Versioning](#versioning)).

### Minecraft maps

A map is published when its YAML metadata has `published: true`. Unpublished maps are never exposed: they are absent from the list and return `404` from the `yaml` and `zip` endpoints.

**`GET /api/v0/shared/minecraft/maps/list`** — JSON array of slugs of all published maps, sorted alphabetically:

```json
["example-map", "map #雪"]
```

**`GET /api/v0/shared/minecraft/maps/{slug}/yaml`** — public metadata of a published map. The internal `published` flag is not included, and keys are `snake_case`:

```json
{
  "slug": "example-map",
  "name": "Example Map",
  "authors": ["Author One", "Author Two"],
  "description": "A short description of the map.",
  "license": "CC BY-SA 4.0",
  "map_version": "1.0.0",
  "release_date": "2026-01-01",
  "minecraft_version": "1.21.4",
  "preview": false,
  "zip_sha256": "0000000000000000000000000000000000000000000000000000000000000000"
}
```

Returns `404 not_found` for an unknown or unpublished slug, and `500 internal_error` if the metadata file cannot be parsed.

**`GET /api/v0/shared/minecraft/maps/{slug}/zip`** — never streams bytes. It returns `200` with `X-Accel-Redirect: /_internal/minecraft-map-archives/<filename>`, `Content-Disposition: attachment; filename="<slug>.zip"` (so browsers save it as `<slug>.zip` instead of `zip.zip`), and `{"status":"ok"}`, so nginx serves the archive (see the nginx snippet above). It requires the map to be published, to have `preview: false`, and to have a matching ZIP in the shared directory; otherwise it returns `404 not_found`.

### Minecraft worlds

Worlds follow the same publication rules as maps: only YAML files with `published: true` are exposed.

**`GET /api/v0/shared/minecraft/worlds/list`** — JSON array of slugs of all published worlds:

```json
["example-world"]
```

**`GET /api/v0/shared/minecraft/worlds/{slug}/yaml`** — public metadata of a published world, without the `published` flag:

```json
{
  "slug": "example-world",
  "name": "Example World",
  "description": "A completed MGDS server world.",
  "minecraft_version": "1.21.4",
  "release_date": "2026-01-01",
  "zip_sha256": "0000000000000000000000000000000000000000000000000000000000000000"
}
```

Returns `404 not_found` for an unknown or unpublished slug.

**`GET /api/v0/shared/minecraft/worlds/{slug}/zip`** — returns `200` with `X-Accel-Redirect: /_internal/minecraft-world-archives/<filename>`, `Content-Disposition: attachment; filename="<slug>.zip"`, and `{"status":"ok"}`, mirroring the map ZIP endpoint. The world must be published and have a matching ZIP; otherwise `404 not_found`.

### Minecraft screenshots

Every valid YAML file in `minecraft_screenshots/` is exposed; screenshots do not have a `published` flag yet.

**`GET /api/v0/shared/minecraft/screenshots/list`** — JSON array of all screenshot slugs, sorted alphabetically:

```json
["example-screenshot", "sunset"]
```

**`GET /api/v0/shared/minecraft/screenshots/{slug}/yaml`** — public metadata of a screenshot, with `snake_case` keys:

```json
{
  "slug": "example-screenshot",
  "name": "Example Screenshot",
  "tags": ["example", "sky"]
}
```

Returns `404 not_found` for an unknown slug and `500 internal_error` if the metadata file cannot be parsed.

**`GET /api/v0/shared/minecraft/screenshots/{slug}/png`** — returns `200` with `X-Accel-Redirect: /_internal/minecraft-screenshots/<filename>` and `Content-Type: image/png`, so nginx serves `data/shared/minecraft_screenshots/<slug>.png` without copying it through Rust. The metadata file and PNG must both exist; otherwise `404 not_found` is returned. Corrupt metadata returns `500 internal_error`.

### Instructions

Every valid YAML file in `instructions/` is exposed; instructions do not have a `published` flag yet.

**`GET /api/v0/shared/instructions/list`** — JSON array of all instruction slugs, sorted alphabetically:

```json
["alpha", "example-instruction"]
```

**`GET /api/v0/shared/instructions/{slug}/yaml`** — public metadata of an instruction. Keys are `snake_case`:

```json
{
  "slug": "example-instruction",
  "name": "Example Instruction",
  "authors": ["Author One", "Author Two"],
  "description": "A short description of the instruction.",
  "create_date": "2026-01-01",
  "tags": ["example", "guide"]
}
```

Returns `404 not_found` for an unknown slug and `500 internal_error` if the metadata file cannot be parsed or its `slug` does not match the filename.

**`GET /api/v0/shared/instructions/{slug}/markdown`** — Markdown body of an instruction, stored at `instructions_markdown/<slug>.md`:

```json
{
  "markdown": "# Example\n\nSteps."
}
```

The instruction metadata YAML must exist and be valid, and the Markdown file must be present and valid UTF-8; otherwise the endpoint returns `404 not_found` or `500 internal_error`.

### Minecraft servers

Store each server in `data/content/minecraft_servers/<slug>.yaml`. The filename must match the slug. All fields are required. The bundled example lives in `data/examples/minecraft_servers/minecraft_server.example.yaml`.

```yaml
slug: survival
name: Survival
description: Vanilla survival with friends.
host: mc.example.com
port: 25565
published: true
mustWork: true
```

The catalog refreshes every 5 seconds. The checker monitors all valid entries, including unpublished servers. Set the polling interval in the application config.

```yaml
minecraftServers:
  checkDurationInSeconds: 30
```

New servers and servers with a changed host or port report `unknown` until checked. The checker logs a warning when a server with `mustWork: true` goes offline.

Only published servers appear in public responses. Missing or unpublished servers return 404. The `/{slug}/yaml` endpoint returns JSON containing `slug`, `name`, `description`, `host` and `port`. Place optional images in `data/shared/minecraft_servers_previews/<slug>.webp`. The `/{slug}/preview` endpoint uses X-Accel-Redirect and returns 404 when the image is missing.

A status object always has a `status` field:

| Value | Meaning |
| --- | --- |
| `unknown` | Not checked yet |
| `online` | The configured address accepted a TCP connection |
| `offline` | The check failed |
| `shutdown` | The server is marked as intentionally shut down |

When a server is `online`, the checker also sends a Java Edition Server List Ping (handshake with state `status` and a status request) and waits up to 3 seconds for the JSON response. If the server responds with game version and/or player counts, the status object includes:

- `version.name` — the version string reported by the server (for example `"Paper 1.20.4"` or `"Vanilla 1.21"`);
- `version.protocol` — the numeric protocol version, omitted when the server does not report a valid number;
- `players.online` and `players.max` — current and maximum player counts.

Servers that do not answer the status request are still reported as `online`, just without the `version` and `players` fields.

**`GET /api/v0/shared/minecraft/servers/status`** — object mapping every published slug to its status:

```json
{
  "survival": {
    "status": "online",
    "version": { "name": "Paper 1.20.4", "protocol": 765 },
    "players": { "online": 7, "max": 20 }
  },
  "creative": { "status": "online" },
  "modded": { "status": "offline" }
}
```

**`GET /api/v0/shared/minecraft/servers/list`** — published slugs:

```json
{ "servers": ["creative", "modded", "survival"] }
```

**`GET /api/v0/shared/minecraft/servers/{slug}/status`** — status of one published server.

### Discord roles

These endpoints expose the role cache built by the Discord roles service. Guilds and categories are identified by their configured names (see `discord_roles.guilds` in the config).

**`GET /api/v0/discord/roles/guilds`** — array of guild names in the index:

```json
["mgds"]
```

**`GET /api/v0/discord/roles/guilds/{guild_name}/categories`** — array of role category names for one guild:

```json
["games", "regions"]
```

**`GET /api/v0/discord/roles/guilds/{guild_name}/categories/{category_name}/roles`** — array of Discord role objects for one category, serialized by serenity. Each object includes `id`, `guild_id`, `name`, `color`, `colors`, `hoist`, `managed`, `mentionable`, `permissions`, `position`, `tags`, `icon` and `unicode_emoji`.

Unknown guild or category names return an empty array (`[]`). When the Discord roles service is not configured, all three routes return `404 not_found`.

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
| `data/content/` | Operator-owned content, including Minecraft map, world, screenshot and instruction metadata and instruction Markdown files |
| `data/shared/` | Operator-owned downloadable archives and source files (for example, map/world zips, preview images and original screenshot PNGs) |
| `data/examples/` | Bundled metadata examples and the resource unpacking version marker |

Instruction metadata lives in `data/content/instructions/<slug>.yaml`. Each file uses `camelCase` keys:

```yaml
slug: "example-instruction"
name: "Example Instruction"
authors: ["Author One", "Author Two"]
description: "A short description of the instruction."
createDate: 2026-01-01
tags: ["example", "guide"]
```

The `slug` must match the filename. The instructions store scans the directory for `*.yaml` files and keeps a sorted slug list together with cached parsed metadata and Markdown bodies in memory. The cache is rebuilt every 20 seconds by the index scheduler, so added, removed or edited instruction files and Markdown appear without a restart while requests avoid disk reads. Instruction Markdown files live in `data/content/instructions_markdown/<slug>.md`. The bundled example is copied to `data/examples/instructions/instruction.example.yaml`.

Screenshot metadata lives in `data/content/minecraft_screenshots/<slug>.yaml`, while the original PNG files live in `data/shared/minecraft_screenshots/<slug>.png`:

```yaml
slug: "example-screenshot"
name: "Example Screenshot"
tags: ["example", "sky"]
```

The `slug` must match the YAML filename and the PNG filename. The slug list is rebuilt every 20 seconds by the index scheduler.

At startup, the server restores missing bundled files, including `data/examples/minecraft_maps/minecraft_map.example.yaml`, `data/examples/minecraft_worlds/minecraft_world.example.yaml`, `data/examples/minecraft_screenshots/minecraft_screenshot.example.yaml` and `data/examples/instructions/instruction.example.yaml`, for the configured resource roots. It preserves existing files and operator edits and records the build version in `data/examples/`. The server creates the directory structure under `data/content/` and `data/shared/` for operator-supplied metadata, Markdown files, screenshot sources and archives.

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
