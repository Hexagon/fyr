# Changelog

Notable changes to Fyr. Versions follow the tags (`vX.Y.Z`, pre-releases `vX.Y.Z-<pre>`); the GitHub release notes list every merged pull request.

## [Unreleased]

Fyr 1.0 turns one computer into an offline knowledge server for a household, camp or community: maps, a searchable library, a local AI assistant and messages, in the browser of every device on your network. No accounts and no cloud. Once the content is downloaded, it works without internet.

### Highlights since 0.9
- **Fill the library from the catalog.** Content Manager downloads Wikipedia, a medical encyclopedia, post-disaster handbooks and maps of 18 European countries, plus a world overview. You see the size and your free disk space first, and an interrupted download can be resumed.
- **Search that understands questions.** Ask "how do glaciers melt" and get the closest articles, even when none contains every word. Misspelled words get a **Did you mean …?** suggestion.
- **A better assistant.** It runs the Qwen3, LFM2 and Gemma 3 model families and answers English and Swedish questions in the same language. The catalog lists models by how much memory your computer has, from 4 GB. The last model loads again after a restart.
- **Full Wikipedia opens.** Very large archives, which 0.9 could not show, now open as quickly as small ones.
- **Maps that are easier to use.** Maps have names instead of file names, place names follow your language, and more map formats work: MapLibre Tiles, older MBTiles files and FlatGeobuf points of interest. Saved places and tracks are better protected against power cuts and accidental overwriting.
- **A new look, made for phones too.** The Overview page shows what is still missing before you go offline. Phones get a bottom menu and a reader that fills the screen.

### Also new if you come from 0.5
- **Search** across books, Wikipedia articles, maps, places and points of interest from one box.
- **Messages**: a public board, plus encrypted channels protected by a passphrase.
- **Answers with sources**: the assistant can look things up in your own library and link to what it used.
- **Reading**: Fyr remembers where you were in each book, with bookmarks and a built-in PDF reader.
- **Navigation**: find places by name, go to coordinates, record GPS tracks, and import and export GPX. MBTiles maps work too.
- **Swedish interface**, built-in **HTTPS** (needed for GPS on phones), and **backup and restore** in Settings.

### Before you upgrade
Your maps, books, models and settings are used as they are. Take a backup first (**Settings → Backup & restore**; on 0.5, copy the data folder), then run `curl -fsSL https://fyr.guide/install.sh | sh -s -- update`. The [upgrade guide](https://fyr.guide/docs/user-manual/#6b-upgrading-from-05x) has the details.

- **Raspberry Pi 4 and older, and PCs without AVX2, need the legacy image.** Since 0.9 the standard image is built for newer processors and stops with an *illegal instruction* error on older ones. Add `--legacy` to the install command (`-Legacy` on Windows). The Raspberry Pi 5 uses the standard image.
- **AI models need more memory than in 0.9**, about three times the size of the model file, in exchange for faster answers. The former default, Qwen2.5 3B, now needs about 7 GB instead of 4 GB. With 8 GB of memory, choose Qwen3 1.7B; with 4 GB, LFM2.5 1.2B.
- **Check that Fyr still asks for a login.** Earlier versions of the install script dropped the admin password on `update`, which left Fyr open to everyone on the network. If yours is open, run the update once more with `--admin-password <password>` (`-AdminPassword` on Windows). From now on, updates keep it.
- **The first start after 0.5 is busier than usual.** Fyr indexes your maps and smaller archives for search in the background.
- **Messages is on by default.** Without an admin password, anyone on your network can post, also alerts that show on the Overview page. Set `FYR_ADMIN_PASSWORD` to control who can post, or turn it off with `FYR_MESSAGING=false`.

### Good to know
- To search inside the articles of a very large archive, such as the full Wikipedia, press **Build index** in Content Manager. It takes hours on a small computer and several GB of disk. Titles are searchable right away.
- Search finds PDFs by title only, and the assistant does not read them. Text inside a PDF is searched once you open it.
- Reading positions and bookmarks stay in each browser. Move them to another device with **Move reading progress**.
- A search stops after about 1.5 seconds, so in a large library it can miss matches. The page tells you when that happens. Search times have not been measured on a Raspberry Pi yet; expect it more often there.
- The assistant cites its sources less often than in the betas, and rarely in follow-up questions. The library passages it was given are still listed under the answer.
- Small AI models make mistakes, and the smallest one writes poor Swedish. Check important answers against the sources.
- Memory figures are measured on ordinary PCs; there are none for Raspberry Pi yet.

The changes are listed under each release candidate and beta below.

### Changed
- Updated third-party libraries in the server, among them those that read EPUB books, backup files and JSON. Backups made with earlier versions can still be restored.
- Single EPUB chapters over 32 MB are skipped when you search in a book.

## [1.0.0-rc.1] - 2026-12-24

### Fixed
- Installers: `update` keeps the admin password. Before, it was dropped unless given again, which left Fyr open to everyone on the network. If you have updated with the script, check that Fyr still asks for a login. `--no-admin-password` (`-NoAdminPassword`) removes the password on purpose.
- Installers: an update downloads the new image before it removes the old container, so Fyr keeps running when the download fails.
- Installers: admin passwords with spaces, quotes, `$` and other special characters work.
- Windows installer: the documented update command works, saved settings are read in Windows PowerShell 5.1 (a custom data folder was forgotten), and read-only mode is kept.
- Linux/macOS installer: `--data-dir` and `--data-volume` can replace the saved data location.
- Maps: a power cut or a full disk while saving points of interest or a track no longer destroys the file.
- Maps: creating a points-of-interest file with a name that is already in use overwrote the existing file with an empty one. Fyr now says that the name is taken.
- Maps: a points-of-interest file that could not be read was shown as empty and could be saved that way, losing its content. Fyr now shows an error instead.
- Settings and the download list survive a power cut while they are being saved.
- Downloads: starting or running several downloads at once could leave one stuck as "queued" or save an outdated list.
- Downloads: progress is no longer written to disk for every megabyte, which spares SD cards.

## [1.0.0-rc.0] - 2026-12-23

### Added
- Content Manager: Wikipedia (Swedish and English), the WikiMed medical encyclopedia and post-disaster handbooks download straight from the catalog. Fyr finds the newest Kiwix edition, shows its size and the free disk space before anything is downloaded, and verifies the checksum when Kiwix publishes one.
- Content Manager: maps of Sweden, its neighbours and other European countries, plus a world overview, download straight from the catalog. Fyr cuts the region out of the Protomaps world map (OpenStreetMap data) itself, without extra tools, and can resume an interrupted map. Add your own regions in `curated-content.json`.
- Catalog entries for books and maps are shown in Swedish when the UI is.
- Search: questions in plain language ("how do glaciers melt") find articles even when no article contains every word. Filler words are ignored and other word endings match, ranked below exact matches.
- Search: questions and other word forms also find text inside Markdown and EPUB books, both in the global search and in the reader's search box.
- Search: **Did you mean …?** suggests a spelling found in your own library when a word looks misspelled.

### Changed
- Maps: maps are listed by name ("Sweden", "Sverige") instead of file name, and a single map opens by itself.
- Maps: without any maps, the page explains how to add one. Visitors without admin access are no longer sent to a page they cannot use.
- Maps: buttons use the same icons as the rest of Fyr instead of emoji, and opening Tools closes the layer panel.
- Search: titles that contain your words as whole words rank above titles that only start with the same letters ("sea" lists "Sea ice" before "Seaweed").
- Content Manager: failed downloads say what went wrong in plain words, in English or Swedish, instead of a raw network error. The technical message is still available for connection and storage errors.
- URL downloads use the file name announced by the server when the address has none (for example `/ebooks/1342`).
- Docker images are started and checked on amd64 and arm64 before they are published.
- fyr.guide is built with [ombryt](https://ombryt.56k.guru). Addresses, section links and design are the same.
- fyr.guide: new screenshots of the Maps page with the current buttons and panels.

### Fixed
- Assistant: answers no longer show citations such as `[2]` for sources that do not exist. The model is told exactly which sources there are, does not see citations from earlier answers, and numbers it still makes up are removed from the answer.
- Assistant: **Use library** no longer lists articles that only share a single word with a longer question. If nothing matches well enough, it says that no passages were found.
- User Manual: the upgrade guide says that a Raspberry Pi 4 or older, and PCs without AVX2, need the `legacy` image.
- Assistant: questions in English or Swedish are answered in the same language more reliably, also when the library sources or earlier answers are in the other one.
- Search in EPUB books no longer matches HTML code, and finds phrases that contain bold or italic text. In Markdown, phrases that continue on the next line are found.
- Maps: the scale bar and the map credits are no longer hidden behind other controls.
- Maps: ferry routes are drawn as thin dashed lines on the water instead of as roads.
- Maps: the credit stored in the map file, such as "© OpenStreetMap", is shown on the map. Before, only the map renderer was named.
- URL downloads: an address that leads to a web page, or to a file type Fyr has no folder for, now fails with an explanation. Before, it was reported as completed while the file stayed hidden in `inbox/`, and a web page named `.zim` showed up as a book.
- Search indexes: deleting a book's or map's index at the moment the background indexer picked that file could bring the index back. It now stays deleted until a build is requested.

### Security
- Updated axios to 1.23.0, which fixes a high-severity advisory (GHSA-6746-99mh-37fc).

## [1.0.0-beta.5] - 2026-12-17

### Added
- Maps: FlatGeobuf (`.fgb`) POI files are drawn on the map and listed in the POI panel (read-only; download as GeoJSON to edit). Before, they were accepted but showed up empty.
- Maps: vector map labels follow Fyr's language (`name:sv`, Shortbread `name_en`/`name_de`), falling back to the local name, and update when the language is switched.
- Maps: PMTiles archives with MapLibre Tiles (MLT, tile type 6) are decoded.
- Library: opening a `.mobi` file says there is no built-in reader and offers the file as a download, instead of asking to pick an EPUB, Markdown, PDF or ZIM.
- Assistant: a **Copy** button under each finished answer copies it as Markdown.

### Changed
- Dev Release: a new push to `dev` cancels a Dev Release that is still running, instead of starting parallel multi-arch builds that push the same `dev` tags.
- fyr.guide: the feature list and FAQ cover search and Messages, and the environment variable tables list `FYR_MESSAGING`, `FYR_FULLTEXT`, `FYR_PLACES` and `FYR_AI_THREADS`.
- Assistant: answers cut off at the mode's maximum length get a note saying so, instead of ending mid-sentence without explanation.
- Assistant: follow-up questions carry up to 40 earlier messages instead of 6; the server still drops the oldest ones that do not fit the model's context.
- Assistant: the chat no longer jumps to the bottom on every streamed word while you scroll up to read, and ⌘+Enter sends on macOS like Ctrl+Enter.
- UI: Content Manager lists files as compact cards on phones, so **Download** and **Delete** no longer scroll out of view.
- UI: Tools converters take two rows instead of four on phones and sit two per row on wide screens.
- UI: Settings is narrower on wide screens; the developer-facing module state editor moved into a collapsed **Advanced** section and the "shared module bus" note is gone.
- UI: the Overview storage bar separates Fyr's own files from other files on the disk.
- UI: the Assistant says "No model yet" with a hint when no model is installed, instead of repeating "select a model" twice.
- UI: Messages and Search use the app's line icons instead of emoji.
- Accessibility: higher contrast for faint text (bottom bar, tile hints) and search highlights, a page heading and browser tab title per page, valid ARIA in search results, and safe-area padding for notched phones in landscape.
- fyr.guide: new screenshots of Maps, Library, Assistant and Search taken with real content, each shown on a laptop and a phone.

### Fixed
- Messages: **Copy** on the Share link works over plain `http://` on the local network. Before, it silently did nothing outside HTTPS or localhost.
- `GET /api/reader/open` answers `.mobi` files with a descriptor (no inline reader) instead of 400.
- Curated catalog: upgrades now replace `DATA_DIR/curated-content.json` with the new bundled catalog if you have not edited it, so new models reach existing installations without deleting the file. Edited catalogs are kept, and startup logs once that a newer catalog is available (#99).
- Running Fyr from the repository without `DATA_DIR` no longer empties the bundled manuals in `public/data/books/` on startup.
- `hexagon/fyr:dev` images are published again after each merge to `dev`. The Dev Release workflow failed on every arm64 build since it ran on closed pull requests, which may not write to the build cache.
- Assistant: choosing another model no longer keeps the previous one in memory as well. Fyr now holds one model at a time and frees the old one before loading the next, so switching models on an 8 GB machine no longer runs out of RAM. Deleting a loaded model in Content Manager also unloads it.
- Assistant: after a restart or power cut, Fyr loads the last loaded model again by itself. Before, guests in password mode could not use the Assistant until an admin opened the page. A model that failed to load is not retried on the next start.
- Settings: **Download backup** was always disabled.
- Search and library: PDF placeholder titles such as "untitled" are ignored, so the filename is shown instead.
- Maps: MBTiles maps went blank when zoomed in past the archive's `maxzoom` (Fyr assumed z14 for vector and z19 for raster). The archive's own zoom range is used now and the deepest tiles are enlarged.
- Maps: MBTiles files without a `format` entry (MBTiles 1.0/1.1, some converters) were served as vector tiles even when they held PNG/JPEG images; the format is now detected from the tiles, and upper-case values such as `PNG` or `jpeg` are understood.
- Maps: a tile missing from a sparse map no longer shows the "renderer error" banner.
- Maps on phones: the map list and the layer panel no longer cover the whole map. The layer panel starts folded and the map list folds once a map is shown.
- Library on phones: Wikipedia infoboxes and thumbnails in ZIM articles fit the screen instead of being cut off at the right edge.
- Assistant on phones: source chips under an answer stay on one line and shorten long titles and file names, instead of breaking letter by letter.

## [1.0.0-beta.4] - 2026-12-05

### Added
- Assistant: Gemma 3 GGUF models (`gemma3`) can generate text. Greedy output matches llama.cpp on the same file. Fyr uses its own Gemma 3 code because Candle's has several bugs (wrong activation function, broken chunked prompt processing, sliding window and 4B+ position scaling ignored).
- Curated model catalog: Gemma 3 4B IT (Q4_K_M, about 5.2 GB of RAM, 8 GB+ systems) for strong multilingual answers. Existing installations keep their own `curated-content.json`: delete it and restart Fyr to get the new list.
- Assistant: prompts use the chat template stored in the model file, so every model gets the format it was trained on. Fyr checks each template when the model loads and falls back to its built-in format for the architecture if the template does not work.
- Content Manager shows each curated model's recommended RAM (`min_ram_gb`).

### Fixed
- Assistant: Mistral and other `llama`-architecture models that are not Llama 3 were prompted in the Llama 3 format. They now get their own format from the model's chat template.
- Assistant: SentencePiece-based models (Llama 2, Mistral, TinyLlama, Phi-3/Phi-3.5) were tokenized incorrectly from the GGUF (wrong space handling, no start token). Tokenization now matches the models' original tokenizers, and Phi-3.5 no longer needs a separate `tokenizer.json`.
- Assistant: reasoning models whose chat template opens the `<think>` block for them (Qwen3 Thinking-2507) now get that prompt, and their reasoning goes to the Thinking block.
- Assistant: a dropped connection (phone screen off, Wi-Fi blip) no longer leaves the server generating an answer nobody receives. Generation stops within one step, so the next question is not stuck at "Preparing response…". While another request is still running, the Assistant now says it is waiting for the previous answer, and a lost connection gets a clear message instead of "network error".
- Assistant: text from your library can no longer imitate a model's own control tokens (such as Gemma's `<end_of_turn>`) to inject turns into the prompt.
- Curated model catalog: Llama 3.2 3B Instruct and Phi-3.5 mini are now tested with Fyr (about 5.9 and 5.2 GB of RAM while answering), and the Phi-3.5 entry no longer says it needs a separate `tokenizer.json`.

## [1.0.0-beta.3] - 2026-12-05

### Added
- Assistant: GGUF models with the `qwen3` (dense Qwen3 models, including Qwen3-2507 Instruct/Thinking) and `lfm2` (Liquid AI LFM2/LFM2.5) architectures can generate text. Small Qwen3 and LFM2 models run noticeably faster than Qwen2.5-3B on older CPU-only machines.
- Assistant: hybrid Qwen3 models answer with thinking switched off, so replies start right away.
- Curated model catalog: new recommendations by system, lightest first — LFM2.5-1.2B-Instruct (4 GB), Qwen3-1.7B (8 GB, new default), LFM2-2.6B (8 GB alternative) and Qwen3-4B-Instruct-2507 (12–16 GB) — all with SHA-256 checksums. Entries carry a recommended `min_ram_gb`; the 14B model is flagged `high_ram`. Existing installations keep their own `curated-content.json`: delete it and restart Fyr to get the new list.

### Changed
- Candle 0.11.1 and tokenizers 0.23: prompt processing is about 16× faster and generation about 2× faster on CPU, but a model now needs roughly three times its file size in RAM (Candle keeps a repacked copy of the weights next to the original). Qwen2.5-3B Q6_K needs about 7 GB instead of 4 GB, so it moved from the default to a 12 GB+ alternative.
- Curated catalog: Qwen2.5-1.5B Q8_0 and Qwen2.5-7B Q8_0 were removed (superseded by Qwen3-1.7B and too large for their tier).

### Fixed
- Curated catalog: the Qwen2.5-7B and 14B download links pointed at files that Qwen's repositories only publish split into parts (404). They now use single-file builds.
- Assistant: the reasoning of thinking models (DeepSeek-R1 distills, Qwen3 Thinking) leaked into the answer text, because the tokenizer dropped the `<think>` tags. It now shows in the collapsible Thinking block again, and a reply that runs out of length while still reasoning says so instead of staying empty.
- Assistant on phones and narrow windows: the model library folds into a one-line bar once a model is chosen, so the chat is no longer pushed far down. The stacked layout no longer stretches the library to half the screen, and on desktop the collapsed library frees the space for the chat.
- Phones: the **More** button in the bottom bar opens the menu sheet again (Assistant, Tools, Content Manager, Settings…). Before, it only dimmed the header.
- Docker images: the User Manual and Developer Manual are bundled in the image, so they appear in the library instead of startup logging `Skipping managed manual sync: source books directory not found`.

## [1.0.0-beta.2] - 2026-12-05

### Changed
- Library reader: the toolbar is a single row (back, title, ZIM ‹ ›, search, bookmark, `⋯`). Text size, theme, the bookmark list, focus mode and file details moved into the `⋯` menu. The "Adapter", "Archive", "Article" and format chips are gone.
- Library on phones and tablets (≤ 1080 px): the library and the open book are shown one at a time instead of stacked; on phones the book fills the screen edge to edge. The in-book search is folded behind a search icon there (`/` still opens it).
- Focus mode now also hides Fyr's top bar and bottom navigation.
- Library panel: **Move reading progress** moved to the bottom of the panel; the supported-formats hint is only shown when the library is empty.

### Fixed
- ZIM articles: links were forced to dark blue, which made them nearly unreadable in Wikipedia's dark mode; the archive's own link colours are used again.
- ZIM articles: no more light 12 px scrollbar over dark articles.

### Security
- Frontend: DOMPurify 3.5.1 and vue-i18n 11.4.25 (advisories GHSA-qm7q-q8h9-jg8q, GHSA-hrxw-jjj6-2g2j, GHSA-786j-gfwp-vhm5, GHSA-9qc3-h48f-7h96).
