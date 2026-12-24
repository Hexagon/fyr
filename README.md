# Fyr

Fyr is an offline-first content platform for maps, books, and knowledge archives.
It runs as a local web server and works without internet once content is present.

> **Project status:** Fyr 1.0 is a **release candidate** (`1.0.0-rc.1`). Interfaces and workflows may still change before 1.0.0.

## Features

- Single-service deployment — no external database, cache server, or sidecar services required
- Offline maps with PMTiles and MBTiles
- Library with EPUB, PDF, Markdown, and ZIM reading
- Native Fyr ZIM reader service with server-side archive access
- Local AI assistant for GGUF models
- Download queue and local content management for maps, books, models, POI, and misc files
- Messages: a public board (with info/need/offer/alert posts, locations and pinned notices) plus end-to-end encrypted passphrase channels — no accounts, works on plain-HTTP hotspots
- Backup & restore of settings, POIs and messages from Settings (admin), plus device-to-device export of encrypted channel keys and reading progress
- Tools: unit converters and encryption/ciphering utilities (AES, Base64, ROT13, hashing) — fully offline on your local Fyr deployment

## Quick Install

The fastest way to try Fyr is with the official hosted installer:

**Linux / macOS**
```bash
curl -fsSL https://fyr.guide/install.sh | sh
```

**Windows PowerShell**
```powershell
irm https://fyr.guide/install.ps1 | iex
```

The installer handles Docker setup, data persistence, and remembers your settings for future upgrades. To update later, add the `update` argument:

```bash
curl -fsSL https://fyr.guide/install.sh | sh -s -- update
```

If you need the compatibility-first legacy image on older hardware, use the installer shortcut:

```bash
curl -fsSL https://fyr.guide/install.sh | sh -s -- --legacy
```

```powershell
& ([scriptblock]::Create((irm https://fyr.guide/install.ps1))) -Legacy
```

To try the newest pre-release (beta/rc), pass `next` (or an exact tag such as `v1.0.0-beta.0`); later `update` runs stay on it until you switch back with `latest`:

```bash
curl -fsSL https://fyr.guide/install.sh | sh -s -- next
```

To serve HTTPS (needed for GPS / My Location on phones over the LAN) with a self-signed certificate, add `--https` (`-Https` on Windows), or set `FYR_TLS=self-signed` yourself; see the [User Manual §2a](/docs/user/USER_MANUAL.md#2a-https-and-trusting-this-server).

```bash
curl -fsSL https://fyr.guide/install.sh | sh -s -- --https
```

See [fyr.guide/#installation](https://fyr.guide/#installation) for the full installation guide, including manual Docker commands, building from source, and Raspberry Pi deployment.

## One-Minute Start (From Source)

If you have Rust installed and prefer to build locally:

```bash
cargo build --release -p server --bin fyr
./target/release/fyr
```

For a CPU-tuned local build on the same machine that will run Fyr, enable Rust's auto-detected native target features:

```bash
RUSTFLAGS="-C target-cpu=native" cargo build --release -p server --bin fyr
./target/release/fyr
```

PowerShell:

```powershell
$env:RUSTFLAGS="-C target-cpu=native"
cargo build --release -p server --bin fyr
.\target\release\fyr.exe
Remove-Item Env:RUSTFLAGS
```

Open `http://localhost:8080` on the same machine.

## Installation & Deployment

The canonical installation guide lives at [fyr.guide/#installation](https://fyr.guide/#installation) and includes:

* Building from source for development workflows.
* Running with Docker (both Production and Dev releases) on an existing system.
* Installing and running Fyr on a clean Raspberry Pi OS setup.

Docker release tags are intentionally simple:

* `hexagon/fyr:latest` and `hexagon/fyr:vX.Y.Z` are optimized defaults.
* `hexagon/fyr:legacy` and `hexagon/fyr:vX.Y.Z-legacy` are compatibility-first fallbacks.
* `hexagon/fyr:next` (and `next-legacy`) follow the newest pre-release, for example `v1.0.0-beta.0`; `hexagon/fyr:dev` is an untested snapshot of the `dev` branch.
* `hexagon/fyr:pc-legacy` and `hexagon/fyr:rpi-legacy` are explicit legacy targets for older PCs and older Raspberry Pi-class arm64 hardware.

## Documentation Map

- Website + installation playbooks: [fyr.guide](https://fyr.guide/) (step-by-step [guides](https://fyr.guide/guides/); site sources and build in `docs/build/`, see Developer Manual §7)
- End-user operations and troubleshooting: [/docs/user/USER_MANUAL.md](/docs/user/USER_MANUAL.md)
- Architecture and implementation details: [/docs/developer/DEVELOPER_MANUAL.md](/docs/developer/DEVELOPER_MANUAL.md)
- Contributor workflow and validation requirements: [/CONTRIBUTING.md](/CONTRIBUTING.md)
- Repository governance and ownership boundaries: [/AGENTS.md](/AGENTS.md)

## Data Management

Fyr stores user content in a persistent data directory (`./public/data` by default, `/data` in Docker).
See [fyr.guide/#installation](https://fyr.guide/#installation) for persistence setup and the [User Manual data layout section](/docs/user/USER_MANUAL.md#6-data-storage-layout) for folder-level details.
Upgrading from 0.5.x? Take a backup first and follow the [upgrade guide](/docs/user/USER_MANUAL.md#6b-upgrading-from-05x); admins can back up and restore server data from **Settings → Backup & restore** ([§6a](/docs/user/USER_MANUAL.md#6a-backup-and-restore)).

## License

This repository is licensed under MIT. See [LICENSE](LICENSE).