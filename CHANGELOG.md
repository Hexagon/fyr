# Changelog

Notable changes to Fyr. Versions follow the tags (`vX.Y.Z`, pre-releases `vX.Y.Z-<pre>`); the GitHub release notes list every merged pull request.

## [Unreleased]

### Added
- Assistant: GGUF models with the `qwen3` (Qwen3 0.6B–32B, Qwen3-2507 Instruct/Thinking) and `lfm2` (Liquid AI LFM2/LFM2.5) architectures can generate text. Small Qwen3 and LFM2 models run noticeably faster than Qwen2.5-3B on older CPU-only machines.
- Assistant: hybrid Qwen3 models answer with thinking switched off, so replies start right away.

### Changed
- Candle 0.11.1 and tokenizers 0.23.

### Fixed
- Assistant: the reasoning of thinking models (DeepSeek-R1 distills, Qwen3 Thinking) leaked into the answer text, because the tokenizer dropped the `<think>` tags. It now shows in the collapsible Thinking block again, and a reply that runs out of length while still reasoning says so instead of staying empty.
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
