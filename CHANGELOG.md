# Changelog

All important changes to Osu! Library Recovery will be recorded in this file.

## v3.0.0 — Pure Rust + egui Rewrite (Unreleased)

- Rewrote the entire workspace from C#/.NET + Avalonia into a **100% pure Rust** 7-crate Cargo workspace (`recovery-core`, `recovery-osu-api`, `recovery-local`, `recovery-packaging`, `recovery-import`, `recovery-downloads`, `recovery-app`) with **`egui` / `eframe`** desktop UI.
- Replaced SQLite with pure-Rust ACID transactional **`redb`** (`jobs.redb`) for crash-safe job persistence, item-level resume, and finished staging cleanup — zero C/C++ build dependencies on Windows.
- Embedded the multi-resolution Windows `.ico` resource natively via `build.rs` (`windres`) and configured `windows_subsystem = "windows"` for release builds.
- Kept full feature parity: account discovery (OAuth v2 + public web/curl fallback), read-only local osu!lazer & osu! Stable scanning, manifest/replay/log/`.osz` artefact import, 3-way game-presence filtering, virtualized 10,000+ row list with lazy LRU cover art, per-map variant overrides (`Auto` / `No Video` / `Full`), local Full & No Video packaging, `BeatmapDownloadProvider` abstraction (Mino + custom HTTPS mirror fallback), HTTP `Range` byte-range resume, 30s stall timeout, live `MB` / `%` / `KB/s`–`MB/s` speed display, parallel downloads (1–6), native `rfd` file/folder pickers, read-only `ImportVerificationService`, pre-flight Auto-Import validation, cancellation controls, and non-secret `settings.json` persistence.

### Stack Comparison (Before vs After)

| Metric / Component | Before (`v2.1.0` C#/.NET 10) | After (`v3.0.0` Rust + `egui`) |
| --- | --- | --- |
| Runtime & UI | .NET 10 LTS + Avalonia 12 + SkiaSharp | Native Rust 2024 + `egui` / `eframe` 0.31 |
| Job Store | SQLite (`Microsoft.Data.Sqlite`) | Pure-Rust ACID `redb` (`jobs.redb`) |
| Networking / TLS | `HttpClient` | `tokio` + `reqwest` (`native-tls` Win / `rustls` Linux) |
| Windows Portable `.exe` | 50.79 MB | **11.12 MB** (~78% smaller) |
| Windows Portable `.zip` | 45.27 MB | **5.98 MB** (~87% smaller) |
| Release Test Run | ~3.0 s (`vstest`) | **0.16 s** (`cargo test --workspace --release`) |

## v2.1.0 (C#/.NET Archive Milestone)

- Persist non-secret UI preferences (`settings.json`) across sessions (target game, paths, output mode, variant, mirror settings, parallel count) without storing API secrets or tokens.
- Pre-check Auto-Import client targets before downloading packages so missing client paths are reported immediately with actionable guidance.
- Stream live byte-level progress (`MB` / `%` / `KB/s`–`MB/s`) into the recovery bar even for single-map jobs, add a 30-second per-read stall timeout, and expose configurable parallel downloads (1–6).
- Add cancellation controls (**Cancel scan**, **Cancel discovery**, status-bar **Cancel**), an always-visible activity progress bar, live scan updates in the status bar, and faster lazer hashed-file prefiltering.
- Add open-source community documentation (`CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`) and GitHub issue templates.
- Add `IBeatmapDownloadProvider` abstraction (`MinoDownloadProvider` default plus configurable HTTPS `CustomUrlDownloadProvider` with automatic fallback) and HTTP `Range` byte-range resume for interrupted transfers.
- Support local **No Video** packaging from readable Stable `Songs/` folders and local `.osz` archives (`LocalPackageBuilder`), plus per-map variant overrides (`Auto` / `No Video` / `Full`) in the workspace and queue.
- Check identical SHA-256 packages in `StableImportHandoff` to avoid false conflict failures on resume, add read-only post-handoff `ImportVerificationService` (`SubmittedToClient` → `ImportVerified`), and enforce disk-space pre-checks before staging/writing.
- Upgrade the desktop workspace: remove the hardcoded default username, add native Browse pickers (storage folder, output folder/ZIP, JSON/CSV manifest export), add **Retry failed**, **Verify imports**, **Open output**, **Reset library**, and **Clean finished staging** actions, complete map-status filters, and bound thumbnail cache + reuse row ViewModels.
- Upgrade GitHub Actions CI to publish Windows/Linux portable artifacts with `SHA256SUMS.txt` alongside Release test runs.
- Verify stale embedded Set IDs using the requested set's official checksum list, requiring every beatmap to match. Set 18260 now validates without changing its files.
- Retry truncated archive entries up to three attempts; keep incomplete files rejected and report repeated transfer failures clearly.
- Use English throughout game-presence controls and scan results. Show the visible/total map count and correct the not-confirmed counter tooltip.
- Recover legacy archives without embedded Set IDs only when every beatmap checksum matches the requested set's metadata on osu!. Apply the same checks to downloads, local packages, staging and resume; keep mismatched/unverifiable packages rejected.
- Show three game-presence filters (`All maps`, `Already in osu!`, `Not yet in osu!`). Automatically rescan when selecting a presence filter and deselect hidden maps; keep recovery-result filtering separate under More filters.
- Match legacy game files without Set IDs to catalog candidates only through their official beatmap checksums. Packages outside game storage do not count as present in osu!.
- Replace hidden selections with Select visible/Select missing, clear all selections with Clear, and show per-map failure reasons directly in the list.
- Fix the filter flyout clipping its minimum-plays control; verify the populated workspace at its 1100 × 720 minimum size.
- Verify live Mino cancellation and resume in fresh processes without rewriting completed output; retain conflicting files and validated staging. Add coverage through the desktop Start/Cancel/Resume commands.
- Refresh the desktop workspace with a compact source sidebar, persistent recovery settings, readable beatmap rows without horizontal scrolling, and clearer selected/error/completed states.
- Explain empty searches separately from an empty library; disable Start until maps are selected and inputs are available, and expose per-map failure details.
- Removed Nerinyan requests and UI settings. Automatic downloads now use the user-selected Mino (catboy.best) mirror, named in the recovery panel.
- Preserve saved-job IDs when resuming so legacy settings do not force another download or client submission.
- Added Mino Full/No Video route checks, username-to-package workflow coverage and legacy-job resume regressions.
- Defer cover downloads until rows are displayed, preventing requests for every offscreen map in large libraries.
- Show local scan results in the main status; test write failure and resume after restarting the workspace.
- Exercise native Windows folder recovery, output conflicts and restart/resume; measure a 10,000-set synthetic scan.
- Require an identified import target instead of falling back to an ambiguous file association; report early client launch failures.
- Reject recognised video files when No Video is requested, including staged and reused output packages.
- Clarify provider download failures and add interrupted-stream, cancellation and import-target regression tests.
- Validate local recovery without a database through an isolated osu!lazer import and user-confirmed gameplay; record remaining beta checks.
- Added local recovery candidates without account discovery, including unpublished beatmaps.
- Added Full packages from readable Stable folders and reuse of selected local `.osz` packages.
- Added manifest schema version 1, compatibility with earlier manifests, and export without downloads.
- Connected replay, manifest, log and package selection to the desktop workspace.
- Added SQLite job persistence, item-level resume, package revalidation and retained staging.
- Added bounded download retries and package revalidation.
- Added archive content, CRC, audio, Set ID and path checks; preserve conflicting output files.
- Report client submissions separately from verified imports and download failures.
- Added recovery regression tests, a repository NuGet source and Windows/Linux build-test CI.

## v2.0.0

- Added Windows Portable Executables
- Added Linux Portable Executables
- Fixed bugs
- UI Updates
- Added Linux Support
- Fixed bugs
- Now support Osu! Stable
- Fixed beatmap download
- Added beatmap validation


## v1.0.0

- Initial release
