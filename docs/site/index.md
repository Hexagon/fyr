---
# The front page and installation guide. What is above the text is shown by ombryt's product theme, which has the
# fields described on https://ombryt.56k.guru/guide/product-sites/.
title: Fyr
seo_title: "Fyr | Offline Maps, Books, and Local AI — Self-Hosted"
description: "Fyr is a self-hosted offline knowledge server for maps, books, and local AI. Runs on a Raspberry Pi, a homelab, or any Linux box — no internet required once content is loaded."
updated: 2026-12-26
layout: product.html
nav_exclude: true

hero:
  badge: { title: Pre-release, url: https://github.com/Hexagon/fyr/releases, version: true }
  title: Knowledge, tools, maps, AI
  tagline: Off-grid. Offline.
  text: Fyr helps you preload maps, encyclopedias, books, and practical utilities for off-grid use. Run it on a Raspberry Pi, homelab, or Linux host, and add optional on-device AI inference so your system stays useful when the internet goes down.
  image: { src: /img/hero.png, alt: "", width: 1376, height: 768, widths: [1376], formats: [avif, webp] }
  actions:
    - { title: Get Started, url: "#installation" }
    - { title: View Interface, url: "#preview" }

sections:
  - type: cards
    id: features
    title: Everything you need, completely offline.
    text: Access and manage a vast library of knowledge from a single local interface.
    items:
      - title: "Offline Maps"
        icon: map
        text: "Render vector and raster maps locally using PMTiles and MBTiles, with absolutely no external tile server required."
      - title: "Native Library"
        icon: book
        text: "Read EPUB, PDF, Markdown, and ZIM files (Wikipedia & Kiwix-format) entirely on-device. Download maps, books, and AI models directly from the UI."
      - title: "Local AI Assistant"
        icon: bolt
        text: "Chat with local GGUF language models — Qwen, LFM2, Gemma, Llama, Phi, and more — without sending a single byte to the cloud. No GPU required; runs on CPU on any hardware including Raspberry Pi."
      - title: "Search Everything"
        icon: search
        text: "One search box across Wikipedia article text, books, maps, places, and saved points. Full-text and place indexes are built in the background on the device."
      - title: "Local Messages"
        icon: chat
        text: "A shared Board for notices and alerts, plus end-to-end encrypted channels for groups. Everyone on the network or hotspot can talk — no internet, no accounts."
      - title: "Private by Design"
        icon: shield
        text: "No accounts, no subscriptions, no telemetry. What you read, search, and ask stays inside your own network — always."
      - title: "Raspberry Pi Ready"
        url: "#installation"
        icon: chip
        text: "Native `linux/arm64` support. Deploy Fyr on a Raspberry Pi and optionally turn it into a standalone Wi-Fi hotspot for fully off-grid access."
      - title: "Serve Your Whole Network"
        icon: wifi
        text: "Bind to your LAN or turn a Raspberry Pi into a Wi-Fi hotspot. Every device on the network gets access to maps, books, and AI — no app installs needed."
      - title: "Single Binary"
        icon: box
        text: "Fyr is one self-contained executable. No database server, no cache layer, no extra services to install or keep running."
  - type: cards
    id: use-cases
    title: Who is Fyr for?
    text: Pick the setup that matches yours — each guide walks through it step by step.
    columns: 4
    items:
      - title: "An emergency knowledge server"
        url: "/guides/off-grid-emergency-knowledge-server/"
        label: "Preparedness & off-grid"
        text: "Preload maps, Wikipedia, and manuals on a Pi with its own Wi-Fi hotspot — useful when the grid or the internet is down."
      - title: "Offline Wikipedia on a Raspberry Pi"
        url: "/guides/offline-wikipedia-raspberry-pi/"
        label: "Homelab & self-hosters"
        text: "Serve Kiwix ZIM archives — Wikipedia, Wiktionary, Stack Exchange — to every browser on your LAN."
      - title: "A self-hosted offline maps server"
        url: "/guides/offline-maps-server/"
        label: "Cabins, boats & field work"
        text: "OpenStreetMap from PMTiles or MBTiles, rendered in the browser with no tile server or map API key."
      - title: "A local AI assistant, no GPU"
        url: "/guides/local-ai-assistant-offline/"
        label: "Privacy-first AI"
        text: "Chat with Qwen3, LFM2, Gemma 3, Qwen2.5, Llama 3.2, or Phi-3.5 GGUF models on CPU — prompts never leave your network."
    after: Schools, libraries, and kiosks can run Fyr in strict read-only mode. Weighing alternatives? See the [comparison with Kiwix, Internet-in-a-Box, and Ollama](/compare/).
  - type: screenshots
    id: preview
    title: Designed for speed and clarity.
    text: "The same offline maps, library, assistant and search on a laptop or a phone. Real content: a Sweden map, the Swedish Wikipedia and a 1.2B model on CPU."
    address: http://fyr.local:8080
    image: { width: 1600, height: 900, widths: [800, 1600, 2560], formats: [avif, webp], sizes: "(min-width: 1088px) 860px, calc(100vw - 34px)" }
    phone: { width: 780, height: 1688, widths: [480, 780], formats: [avif, webp], sizes: 220px }
    items:
      - title: Maps
        image:
          src: /img/screenshot-1.png
          alt: "Fyr Maps page: an offline OpenStreetMap vector map of central Stockholm with labels in the UI language, the map picker and layer panel"
        phone:
          src: /img/screenshot-1-mobile.png
          alt: "Fyr Maps: the Maps page on a phone: the Stockholm map with folded panels and the bottom navigation"
      - title: Library
        image:
          src: /img/screenshot-2.png
          alt: "Fyr Library page: the Library reading the Swedish Wikipedia article on the right of public access from a full Wikipedia ZIM archive"
        phone:
          src: /img/screenshot-2-mobile.png
          alt: "Fyr Library: the same Wikipedia article in the phone reader"
      - title: Assistant
        image:
          src: /img/screenshot-3.png
          alt: "Fyr Assistant page: the Assistant answering a question with the LFM2.5 1.2B GGUF model on CPU, with Precise, Balanced and Creative modes and the Use library switch"
        phone:
          src: /img/screenshot-3-mobile.png
          alt: "Fyr Assistant: the Assistant on a phone with the model library folded into one line"
      - title: Search
        image:
          src: /img/screenshot-4.png
          alt: "Fyr Search page: global search for Kiruna returning towns, churches and hospitals from the offline map place index in a few milliseconds"
        phone:
          src: /img/screenshot-4-mobile.png
          alt: "Fyr Search: global search on a phone"
  - type: content
    id: installation
    title: Get Fyr Running
    text: Choose the setup path that fits your environment. See also the [release notes](https://github.com/Hexagon/fyr/releases) and [Docker Hub](https://hub.docker.com/r/hexagon/fyr).
  - type: faq
    id: faq
    title: Frequently Asked Questions
    items:
      - question: "Can Fyr run fully offline?"
        answer: "Yes. Fyr is designed for offline-first operation. Once your content is downloaded, maps, books, local AI models, and utilities can be used without internet connectivity."
      - question: "Does Fyr work on Raspberry Pi?"
        answer: "Yes. Fyr supports `linux/arm64` and is suitable for Raspberry Pi 64-bit deployments, including standalone hotspot-style setups for off-grid access."
      - question: "Can Fyr read ZIM archives like Wikipedia dumps?"
        answer: "Yes. Fyr includes native ZIM parsing for Kiwix/Wikipedia-style offline archives, alongside EPUB, PDF, and Markdown reading support."
      - question: "Is my data sent to cloud AI services?"
        answer: "No. Fyr’s local AI workflow is built around on-device GGUF models, so prompts and data can stay inside your own network."
      - question: "What content can I load into Fyr?"
        answer: "OpenStreetMap vector and raster tiles (PMTiles and MBTiles), Wikipedia and Kiwix ZIM archives, Project Gutenberg and other EPUB books, PDF and Markdown documents, and GGUF language models (Qwen3, LFM2, Gemma 3, Qwen2.5, Llama 3.2, Phi-3.5, and others). Fyr includes a curated catalog to help you get started."
      - question: "Can multiple devices on my network use Fyr at the same time?"
        answer: "Yes. Bind Fyr to your LAN interface (`FYR_HOST=0.0.0.0`) and any phone, tablet, or laptop on the same network can access it through a browser — no app installs required. On a Raspberry Pi you can also set up a standalone Wi-Fi hotspot so devices connect directly."
      - question: "Can people on the network message each other?"
        answer: "Yes. Messages has a shared Board for notices and alerts, and end-to-end encrypted channels protected by a passphrase that the server never sees. It works on a hotspot with no internet. With an admin password set, only the admin posts unless you also set `FYR_GUEST_MESSAGING=true`."
      - question: "Does GPS / My Location work on phones?"
        answer: "Yes, over HTTPS. Browsers only share location with secure pages, so run Fyr with `FYR_TLS=self-signed` (installer: `--https`) and accept the certificate once on each device, or use your own certificate with `FYR_TLS_CERT`/`FYR_TLS_KEY`."
      - question: "Which AI model should I use on a Raspberry Pi?"
        answer: "Fyr’s curated catalog recommends Qwen3-1.7B (Q4_K_M, about 1.1 GB) on a Raspberry Pi 5 with 8 GB RAM and LFM2.5-1.2B-Instruct (Q4_K_M, about 0.7 GB) on 4 GB boards. Gemma 3 4B is the multilingual pick for 8 GB, and machines with 12–16 GB of RAM can step up to Qwen3-4B-Instruct-2507. Inference runs on the CPU — no GPU needed. See the [local AI guide](/guides/local-ai-assistant-offline/)."
      - question: "Can I lock Fyr down for guests, classrooms, or a public kiosk?"
        answer: "Yes. Set `FYR_ADMIN_PASSWORD` so guests can browse and read while only the admin can download, import, or change settings, or set `FYR_READONLY=true` for a strict read-only kiosk where every change is refused by the server."
      - question: "How is Fyr different from Kiwix or Internet-in-a-Box?"
        answer: "Kiwix focuses on ZIM archives and Internet-in-a-Box bundles many separate apps. Fyr combines ZIM, EPUB, PDF, and Markdown reading with offline maps and a local AI assistant in a single binary with one web interface. Read the [full comparison](/compare/), including where the alternatives are the better choice."
  - type: cards
    id: documentation
    title: Full Documentation
    text: Use the docs below for role-specific guidance. Fyr 1.0 is a release candidate, so check docs with each upgrade.
    columns: 2
    items:
      - title: "README"
        url: "https://github.com/Hexagon/fyr/blob/main/README.md"
        icon: page
        text: "Project overview, quick start, and a navigation hub for all canonical docs."
      - title: "Contributing"
        url: "https://github.com/Hexagon/fyr/blob/main/CONTRIBUTING.md"
        icon: plus
        text: "Branching strategy, validation checklist, and documentation update requirements."
      - title: "User Manual"
        url: "/docs/user-manual/"
        icon: book
        text: "Detailed usage reference for access control, AI setup, data directories, and troubleshooting."
      - title: "Developer Manual"
        url: "/docs/developer-manual/"
        icon: code
        text: "Architecture diagrams, API endpoints, project structure, and contribution guidelines."

software:
  applicationCategory: UtilitiesApplication
  applicationSubCategory: Offline knowledge server
  operatingSystem: Linux, macOS, Windows (Docker); Raspberry Pi OS 64-bit
  releaseNotes: https://github.com/Hexagon/fyr/releases
  downloadUrl: https://hub.docker.com/r/hexagon/fyr
  installUrl: https://fyr.guide/#installation
  screenshot:
  - https://fyr.guide/img/screenshot-1.png
  - https://fyr.guide/img/screenshot-2.png
  - https://fyr.guide/img/screenshot-3.png
  - https://fyr.guide/img/screenshot-4.png
  image: https://fyr.guide/img/og-image.jpg
  featureList:
  - Offline vector and raster maps from PMTiles and MBTiles
  - Reader for EPUB, PDF, Markdown and Kiwix ZIM archives (e.g. offline Wikipedia)
  - Local CPU-only AI assistant for GGUF models (Qwen3, LFM2, Gemma 3, Qwen2.5, Llama, Phi-3.5)
  - Download queue and content manager
  - Password-protected admin mode and strict read-only kiosk mode
  - Offline unit converters and encryption tools
  offers:
    '@type': Offer
    price: '0'
    priceCurrency: USD
  isAccessibleForFree: true
  license: https://github.com/Hexagon/fyr/blob/main/LICENSE
  codeRepository: https://github.com/Hexagon/fyr
  publisher:
    '@type': Organization
    '@id': https://github.com/Hexagon#organization
    name: Hexagon
    url: https://github.com/Hexagon
---

<div class="panels">
<section data-label="Installation">

### Hosted Installer Scripts

The recommended way to install Fyr. A guided setup with persistent settings and easy upgrades.

<div class="tabs" data-labels="Linux / macOS,Windows PowerShell">

```sh
curl -fsSL https://fyr.guide/install.sh | sh
```

```powershell
irm https://fyr.guide/install.ps1 | iex
```

</div>

Open `http://localhost:8080` in your browser to begin.

#### Upgrade to a new version

The installer remembers your settings (port, data directory and more) in `~/.config/fyr/install.conf` (Linux/macOS) or `%APPDATA%\fyr\install.conf` (Windows), and keeps the admin password of the existing container. To upgrade, just add `update`:

<div class="tabs" data-labels="Linux / macOS,Windows PowerShell">

```sh
curl -fsSL https://fyr.guide/install.sh | sh -s -- update
```

```powershell
& ([scriptblock]::Create((irm https://fyr.guide/install.ps1))) -Update
```

</div>

#### All installer arguments

| Argument | Linux / macOS | Windows | Default | Description |
| --- | --- | --- | --- | --- |
| Tag | `latest` / `next` / `dev` / `v1.2.3` / `v1.2.3-beta.0` / `legacy` / `pc-legacy` / `rpi-legacy` | `-Tag` | `latest` | Docker image tag. Default tags are optimized. `next` follows the newest pre-release; the tag is remembered for later updates. |
| Update | `update` | `-Update` | — | Recreate container, preserve data |
| Data dir | `--data-dir` | `-DataDir` | — | Bind-mount host path |
| Data volume | `--data-volume` | `-DataVolume` | `fyr-data` | Named Docker volume |
| Port | `--port` | `-Port` | `8080` | Host port |
| Admin password | `--admin-password` / `--no-admin-password` | `-AdminPassword` / `-NoAdminPassword` | — | Enable admin mode, or turn it off again |
| Read-only | `--readonly` / `--no-readonly` | `-ReadOnly` / `-NoReadOnly` | — | Strict read-only mode |
| HTTPS | `--https` | `-Https` | `off` | Serve HTTPS with a self-signed certificate (GPS / My Location on phones) |
| Own certificate | `--tls-cert` + `--tls-key` | `-TlsCert` + `-TlsKey` | — | Serve HTTPS with your PEM certificate and key (mounted read-only) |
| Certificate names | `--tls-sans` | `-TlsSans` | `auto` | Extra names/IPs for the self-signed certificate (host name and LAN IPs are added automatically) |
| HTTP redirect | `--http-redirect-port` | `-HttpRedirectPort` | — | Also redirect plain HTTP on this port (e.g. 80) to HTTPS |
| HTTPS off | `--no-https` | `-NoHttps` | — | Turn HTTPS off and forget saved HTTPS settings |
| Legacy shortcut | `--legacy` / `--pc-legacy` / `--rpi-legacy` | `-Legacy` / `-PcLegacy` / `-RpiLegacy` | — | Switch to compatibility-first legacy tags |

Run with `--help` (Linux) or `-Help` (Windows) to see this in the terminal.

#### Legacy hardware shortcuts

<div class="tabs" data-labels="Linux / macOS,Windows PowerShell">

```sh
curl -fsSL https://fyr.guide/install.sh | sh -s -- --legacy
```

```powershell
& ([scriptblock]::Create((irm https://fyr.guide/install.ps1))) -Legacy
```

</div>

Use `--pc-legacy` / `-PcLegacy` or `--rpi-legacy` / `-RpiLegacy` when you want to force a specific legacy image family.

#### Try a pre-release

<div class="tabs" data-labels="Linux / macOS,Windows PowerShell">

```sh
curl -fsSL https://fyr.guide/install.sh | sh -s -- next
```

```powershell
& ([scriptblock]::Create((irm https://fyr.guide/install.ps1))) -Tag next
```

</div>

`next` follows the newest beta or release candidate; name an exact version such as `v1.0.0-beta.0` to pin one. Later `update` runs stay on the chosen tag, and the legacy shortcuts work with it (`next-legacy`). Switch back to stable with `latest` / `-Tag latest`.
### Manual Docker Run

Prefer to control the container directly? Use the raw `docker run` command.

```sh
docker run -d --restart unless-stopped --name fyr \
  -p 8080:8080 \
  -e FYR_HOST=0.0.0.0 \
  -e DATA_DIR=/data \
  -v fyr-data:/data \
  hexagon/fyr:latest
```

#### What each flag does

- `-d --restart unless-stopped --name fyr` — Run in detached mode as a persistent service that restarts automatically on boot.
- `-p 8080:8080` — Map host port 8080 to the container's port 8080.
- `-e FYR_HOST=0.0.0.0` — Bind to all network interfaces so other devices on the LAN can connect.
- `-e DATA_DIR=/data` — Set the data directory inside the container.
- `-v fyr-data:/data` — Persist all content (maps, books, models, downloads) in a named Docker volume.

#### HTTPS (needed for GPS / My Location on phones)

Browsers only share location with `https://` pages (or `localhost`). Fyr can serve HTTPS itself with a self-signed certificate stored in the data volume. List the addresses clients use in `FYR_TLS_SANS`, because the container cannot see the host's IPs:

```sh
docker run -d --restart unless-stopped --name fyr \
  -p 8080:8080 \
  -e FYR_HOST=0.0.0.0 -e DATA_DIR=/data \
  -e FYR_TLS=self-signed \
  -e FYR_TLS_SANS=192.168.1.10,fyr.local \
  -v fyr-data:/data \
  hexagon/fyr:latest
```

Then open `https://<host-ip>:8080` and accept the one-time certificate warning after comparing the SHA-256 fingerprint from `docker logs fyr` (see the User Manual, "HTTPS and Trusting This Server"). With your own certificate, mount it read-only and set `FYR_TLS_CERT` / `FYR_TLS_KEY` to the paths inside the container (readable by UID 1000). The healthcheck works in both modes. The port serves only HTTPS once enabled; add `-p 80:80 -e FYR_HTTP_REDIRECT_PORT=80` to redirect plain HTTP (use the same host and container port numbers when redirecting).

#### Environment Variables {#environment-variables}

| Variable | Default | Description |
| --- | --- | --- |
| `FYR_HOST` | `127.0.0.1` | Bind address (use `0.0.0.0` for LAN access) |
| `FYR_PORT` | `8080` | Listening port |
| `DATA_DIR` | `./public/data` | Content storage path |
| `FYR_ADMIN_PASSWORD` | — | Enable password-protected admin mode |
| `FYR_READONLY` | — | Set to `true` for strict read-only mode |
| `FYR_GUEST_MESSAGING` | `false` | With an admin password set, let guests post in Messages |
| `FYR_TRUSTED_PROXIES` | — | Reverse proxy IPs/CIDRs (e.g. `127.0.0.1`) whose `X-Forwarded-For` is trusted for per-client rate limits |
| `FYR_TLS` | `off` | Set to `self-signed` to serve HTTPS with a generated certificate (kept in `DATA_DIR/tls/`) |
| `FYR_TLS_CERT` / `FYR_TLS_KEY` | — | PEM certificate chain and private key paths; set both to serve HTTPS with your own certificate |
| `FYR_TLS_SANS` | — | Extra comma-separated names/IPs for the self-signed certificate |
| `FYR_HTTP_REDIRECT_PORT` | — | Optional plain-HTTP port that redirects to HTTPS |
| `FYR_MESSAGING` | `true` | Set to `false` to turn Messages off |
| `FYR_FULLTEXT` | `on` | Set to `off` to disable the background full-text index for ZIM archives |
| `FYR_PLACES` | `on` | Set to `off` to disable the background place index for vector maps |
| `FYR_AI_THREADS` | `CPU cores` | Override the AI inference thread count |

#### Data Persistence Options

Fyr stores all user data in `DATA_DIR` (`/data` in the container). Choose one of these strategies to keep data across container restarts:

Named volume (simplest):

```text
-v fyr-data:/data
```

Host bind-mount (direct filesystem access):

```text
-v /path/to/fyr-data:/data
```

Windows bind-mount:

```text
-v C:\fyr-data:/data
```

#### Image Tags

- `hexagon/fyr:latest` — Stable production image, optimized by default.
- `hexagon/fyr:next` — Latest pre-release (beta/rc, for example `v1.0.0-beta.0`), optimized by default. `hexagon/fyr:next-legacy` is its compatibility build.
- `hexagon/fyr:dev` — Development snapshot of every change merged to `dev`; for testing only.
- `hexagon/fyr:legacy` — Stable multi-arch legacy build for maximum compatibility.
- `hexagon/fyr:pc-legacy` — Generic x86_64 build for older PCs without AVX2/FMA.
- `hexagon/fyr:rpi-legacy` — Generic arm64 build for older Raspberry Pi-class hardware without dotprod.

Default tags are optimized for newer CPUs and can fail on older hardware with illegal instruction errors. Use `legacy`, `pc-legacy`, or `rpi-legacy` when you need broader compatibility.

#### Linux bind-mount permissions

On Linux-based systems, if you use a host directory bind-mount instead of a named volume, ensure the directory is writable by the container's user (UID `1000`):

```sh
sudo chown -R 1000:1000 /path/to/fyr-data
```

</section>
<section data-label="Platform Setup">

Configure Fyr for Debian-based systems, including Raspberry Pi.

> [!NOTE]
> Run through the **Installation** tab first — it handles Docker and the initial Fyr deployment.

### Wi-Fi Hotspot {#wifi-hotspot}

Turn a Debian-based system with a Wi-Fi adapter (including Raspberry Pi) into a standalone hotspot so phones, tablets, and laptops can connect directly to Fyr — no existing router or internet connection required. Ideal for field use, classrooms, or off-grid deployments.

- **Requires:** A system with a Wi-Fi adapter (built-in or USB). Raspberry Pi 3B+ and newer include built-in Wi-Fi.
- **OS:** Debian-based distribution with `NetworkManager` (the default on Raspberry Pi OS Bookworm, Ubuntu Desktop, and many others).
- **Architecture:** Fyr images natively support `linux/arm64`, matching Raspberry Pi 64-bit OS.

Create the hotspot (replace `Fyr` and `offline-fyr` with your preferred SSID and password):

```sh
sudo nmcli device wifi hotspot \
  ifname wlan0 \
  con-name fyr-hotspot \
  ssid "Fyr" \
  password "offline-fyr"
```

Enable the hotspot to start automatically on every boot:

```sh
sudo nmcli connection modify fyr-hotspot connection.autoconnect yes
sudo nmcli connection modify fyr-hotspot connection.autoconnect-priority 10
```

Bring it up immediately without rebooting:

```sh
sudo nmcli connection up fyr-hotspot
```

Once devices connect to the **Fyr** Wi-Fi network, they can reach Fyr at `http://10.42.0.1:8080` (the default hotspot gateway address assigned by NetworkManager).

For GPS (My Location, track recording) on phones, serve HTTPS: run Fyr with `FYR_TLS=self-signed` (installer: `--https`) and, in Docker, `FYR_TLS_SANS=10.42.0.1`. Devices then use `https://10.42.0.1:8080` and accept the certificate once.

> [!TIP]
> If the device is also connected via Ethernet (`eth0`), NetworkManager will automatically share that connection through the hotspot, giving connected devices internet access when available.
### Quick Verification Checklist

- `docker ps` shows the Fyr container as running.
- Your browser can open `/api/status` on your target host and port.
- The `DATA_DIR` location is writable by the system.
- Port `8080` is not blocked by a firewall or occupied by another service.

</section>
<section data-label="Advanced Setup">

Build Fyr from source when you want to develop, customize, or run local code changes.

### Prerequisites

- Rust stable toolchain
- Node.js 24 (recommended to match CI)
- npm

### Checkout from Git

Clone the repository and check out the tag or branch you want to build:

```sh
git clone https://github.com/hexagon/fyr.git
cd fyr
git checkout main   # or dev, or a specific tag
```

### Build and Run

**1. Build backend binary (includes frontend build automatically):**

```sh
cargo build --release -p server --bin fyr
```

**Optional: build with auto-detected CPU optimizations for the current machine:**

```sh
RUSTFLAGS="-C target-cpu=native" cargo build --release -p server --bin fyr
```

*PowerShell: `$env:RUSTFLAGS="-C target-cpu=native"; cargo build --release -p server --bin fyr`*

**2. Run Fyr:**

```sh
./target/release/fyr
```

*Note: For Windows PowerShell use `.\target\release\fyr.exe`*

*Use the optimized build only on the same class of CPU that built it; for portable binaries across older or mixed hardware, keep the generic build command above.*

That's all — Fyr is a single self-contained binary. No database, cache server, or other services to start.

### Runtime Environment Overrides

The binary reads the same [environment variables](#environment-variables) as the container.

</section>
</div>
