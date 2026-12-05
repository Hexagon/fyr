# Changelog

Notable changes to Fyr. Versions follow the tags (`vX.Y.Z`, pre-releases `vX.Y.Z-<pre>`); the GitHub release notes list every merged pull request.

## [Unreleased]

### Fixed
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
