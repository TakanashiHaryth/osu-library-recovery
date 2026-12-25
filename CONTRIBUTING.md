# Contributing to Beatmap Library Recovery

Thank you for your interest in contributing to **Beatmap Library Recovery** (Rust + `egui` / `eframe`)!

## Core Safety Rules

Every contribution **must** respect these non-negotiable rules:

1. **Read-Only Local Inspection**: Never write directly to osu!lazer's live `client.realm` database or content-addressed `files/` store.
2. **Isolated Staging**: Downloads, temporary files, and embedded `redb` job state must stay outside live osu! storage directories.
3. **Strict Archive Validation**: Never package or hand off unverified downloads. Reject HTML responses, truncated entries, CRC mismatches, path traversal, symlinks, and missing audio.
4. **No Private Data or Copyrighted Assets**: Never commit OAuth secrets, tokens, cookies, `.realm` databases, `.osr` replays, `.osz` beatmap packages, or personal user logs.

## Development Setup

### Prerequisites
- [Rust stable toolchain](https://rustup.rs/) (`rustc`, `cargo`)
- Git
- _(Linux only)_ GUI libraries: `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev`

### Build & Test
```bash
cargo check --workspace
cargo test --workspace --release
```

### Run Desktop Application
```bash
cargo run --release --bin Osu_Library_Recovery
```

## Pull Request Guidelines

1. Create a focused branch (e.g., `feat/my-improvement` or `fix/archive-check`).
2. Add or update unit/integration tests using synthetic fixtures only.
3. Ensure `cargo test --workspace --release` passes with zero errors.
4. Use concise conventional commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`).
5. Explain any safety, filesystem, or network impact in your PR description.
