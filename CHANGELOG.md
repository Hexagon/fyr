# Changelog

Notable changes to Fyr. Versions follow the tags (`vX.Y.Z`, pre-releases `vX.Y.Z-<pre>`); the GitHub release notes list every merged pull request.

## [1.0.0-beta.3]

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

## [1.0.0-beta.2]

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
