# Contributing to Fyr

Thanks for contributing.
This guide is intentionally short and points to canonical docs for details.

## 1. Before You Start

Prerequisites:
- Rust stable (`Cargo.lock` format v4 needs at least 1.78)
- Node.js 24

Helpful references:
- Project overview and install options: [README.md](README.md)
- Development governance and module boundaries: [AGENTS.md](AGENTS.md)
- Full technical workflow and release process: [docs/developer/DEVELOPER_MANUAL.md](docs/developer/DEVELOPER_MANUAL.md)
- End-user behavior reference (for UX-impacting changes): [docs/user/USER_MANUAL.md](docs/user/USER_MANUAL.md)

> **Project status:** Fyr 1.0 is a **release candidate** (`1.0.0-rc.1`), so behavior and tooling may change between releases.

## 2. Branch and PR Flow

- Use `dev` as the integration branch.
- Open feature PRs into `dev`.
- Promote with a PR from `dev` to `main`.
- Stable releases are tagged from `main` as `vX.Y.Z`.

## 3. Required Validation Before PR

Run from repo root:

```bash
cargo test --workspace --all-targets
cargo check -p server
(cd crates/ui/frontend && npm ci && npm test && npm run build)
(cd docs/build && npm ci && npm run build)
```

The docs build needs [ombryt](https://ombryt.56k.guru) 0.3.0 on the `PATH`: download a [release](https://github.com/Hexagon/ombryt/releases/tag/v0.3.0).

## 4. Documentation Update Rules

When behavior changes, update docs in the same PR:
- User-facing behavior: [docs/user/USER_MANUAL.md](docs/user/USER_MANUAL.md)
- Technical behavior: [docs/developer/DEVELOPER_MANUAL.md](docs/developer/DEVELOPER_MANUAL.md)
- Onboarding/quickstart changes: [README.md](README.md)
- Governance/policy updates: [AGENTS.md](AGENTS.md)
- Website install flow updates: [docs/site/index.jinja](docs/site/index.jinja)

## 5. Scope and Licensing Notes

- Respect module ownership in [AGENTS.md](AGENTS.md).
- Source code is MIT licensed (see [LICENSE](LICENSE)).