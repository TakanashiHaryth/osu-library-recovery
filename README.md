<div align="center">

<img src="https://media.tenor.com/EEbyku4nU8gAAAAi/rimuru-spin.gif" width="170" alt="Anime Character"/>
<img src="https://media1.tenor.com/m/ajHV0O5APUMAAAAC/rimuru-rimuru-tempest.gif" width="170" alt="Anime Character"/>
<img src="https://media1.tenor.com/m/T6cnb8csQAMAAAAC/%E3%81%A1%E3%82%87%E3%81%93%E3%81%88%E3%81%84-chocoeiru.gif" width="170" alt="Anime Character"/>

<br>

<img src="https://readme-typing-svg.herokuapp.com?font=Orbitron&weight=700&size=28&duration=3200&pause=900&color=FF5C9D&center=true&vCenter=true&width=760&lines=Recover+your+osu!lazer+beatmap+library;Discover.+Review.+Validate.+Restore.;100%25+Pure+Rust+%C2%B7+Fast+%C2%B7+Safe+by+design." alt="Beatmap Library Recovery introduction" />

<br>

# 🌸 Beatmap Library Recovery (Rust + egui)

### 🦀 100% Pure Rust · 🔍 Account Discovery · 🛡️ Read-Only Safety · 📦 ZIP Bundling · 🚀 osu!lazer & Stable Handoff · 🐧 Windows & Linux

<p>
  <img src="https://img.shields.io/badge/Rust-2024_Edition-DEA584?style=for-the-badge&logo=rust&logoColor=black" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-egui_%2F_eframe-8B5CF6?style=for-the-badge" alt="egui eframe" />
  <img src="https://img.shields.io/badge/osu!-lazer%20%7C%20Stable-FF66AA?style=for-the-badge&logo=osu&logoColor=white" alt="osu!lazer and osu! Stable" />
  <img src="https://img.shields.io/badge/Platform-Windows_%7C_Linux-0078D4?style=for-the-badge&logo=linux&logoColor=white" alt="Windows and Linux" />
</p>

<p>
  <img src="https://img.shields.io/badge/License-MIT-FF5C9D?style=flat-square" alt="MIT License" />
  <img src="https://img.shields.io/badge/Storage-redb_(ACID)-52D6A0?style=flat-square" alt="redb ACID Storage" />
  <img src="https://img.shields.io/badge/Database_Safety-Read_Only-79A8FF?style=flat-square" alt="Read-Only Database Safety" />
  <img src="https://img.shields.io/badge/Version-v3.0.0-FF66AA?style=flat-square" alt="Version v3.0.0" />
</p>

</div>

---

## 🌌 About Beatmap Library Recovery

**Beatmap Library Recovery** is a fast, safe, open-source desktop recovery workspace written in **100% pure Rust** (`egui` / `eframe` + `tokio` + `reqwest` + `redb`) for **osu!lazer** and **osu! (Stable)** players on **Windows** and **Linux**.

It helps players rebuild a playable beatmap library after a reinstall, damaged database, failed storage move, or missing local records — while guaranteeing **zero direct writes** to osu!lazer's live `client.realm` database or content-addressed `files/` store.

> [!IMPORTANT]
> Beatmap Library Recovery is an independent community project. It is not affiliated with, endorsed by, or presented as an official product of osu! or ppy Pty Ltd.

---

## 🔄 Stack Migration: Before (C# / .NET) vs After (Rust)

In **v3.0.0**, the application was rewritten from C# / .NET 10 / Avalonia UI into a **100% pure Rust** desktop workspace with full feature parity:

| Layer / Metric | Before — C# / .NET (`v2.x`) | After — Pure Rust (`v3.0.0`) | Impact |
| :--- | :--- | :--- | :--- |
| **Language & Runtime** | C# 14 on .NET 10 LTS (self-contained CLR) | Rust (2024 edition), native AOT binary | Zero runtime bundle, instant cold start |
| **Desktop UI** | Avalonia UI 12.x (`XAML` + MVVM + SkiaSharp) | `egui` / `eframe` 0.31 (`glow` OpenGL) | Immediate-mode virtualized rows for 10,000+ maps |
| **Async & Concurrency** | `Task` / `Parallel.ForEachAsync` | `tokio` multi-threaded runtime + `Semaphore` | Low-overhead streaming & instant cancellation |
| **HTTP & TLS** | `System.Net.Http.HttpClient` | `reqwest` 0.12 (`native-tls` on Windows, `rustls` on Linux) | Native OS TLS on Windows, zero OpenSSL/C build deps |
| **Job Persistence** | `Microsoft.Data.Sqlite` (`jobs.sqlite3`) | Pure-Rust **`redb`** (`jobs.redb`, ACID B-tree) | Crash-safe transactional store without `sqlite3.c` |
| **Archives & Integrity** | `System.IO.Compression` + manual CRC32 + SHA-256/MD5 | `zip` + `crc32fast` + `sha2` + `md-5` | Pure Rust validation & streaming ZIP bundles |
| **File / Folder Dialogs** | Avalonia `StorageProvider` | `rfd` (native OS dialogs) | Native Windows & Linux file/folder pickers |
| **Windows Portable `.exe`** | **50.79 MB** (single-file self-contained) | **11.12 MB** (LTO + stripped + embedded `.ico`) | **~78% smaller** |
| **Windows Portable `.zip`** | **45.27 MB** | **5.98 MB** | **~87% smaller** |
| **Release Test Execution** | ~3.0 s (`vstest` / xUnit) | **0.16 s** (`cargo test --workspace --release`) | **~18× faster** |

---

## ✨ Key Capabilities

- **🔍 Online & Local Discovery**: Resolve osu! username or numeric user ID (OAuth v2 or public web fallback), paginate `most_played` with repeated-page loop protection, merge `recent` scores when authenticated, and scan local osu!lazer (`files/`, `client.realm` references) and osu! Stable (`Songs/`) folders in strict read-only mode.
- **📄 Artefact Evidence Import**: Import `.json` manifests (schema v1 & legacy), `.osr` replays (with checksum lookup when OAuth credentials are provided), `.log` files, and local `.osz` packages.
- **🎯 3-Way Game Presence Filtering**: Filter by **All maps**, **Already in osu!**, or **Not yet in osu!** with automatic read-only scanning, official checksum matching for legacy ID-less maps, and separate recovery-result filtering under **More filters**.
- **⚡ High-Performance Virtualized UI**: Smoothly handles 10,000+ beatmaps using `egui` row virtualization, deferred LRU cover art thumbnails (max 500 cached), real-time search/sort/filter, per-map variant overrides (**Auto / No Video / Full**), and native file/folder pickers (`rfd`).
- **📦 Local-First Full & No Video Packaging**: Reuses readable Stable `Songs/` folders and local `.osz` packages first — including stripping video entries locally for **No Video** — before falling back to downloads.
- **🌐 Configurable Download Providers & Byte-Range Resume**: Defaults to **Mino (`catboy.best`)** with optional **Custom HTTPS mirror** templates (automatic fallback), HTTP `Range` byte-range resume (`206 Partial Content`), 30-second stall detection, live `MB` / `%` / `KB/s`–`MB/s` speed display, and configurable parallel downloads (**1–6**).
- **🛡️ Strict Archive Integrity**: Validates ZIP headers, CRC32 checksums, path-traversal/symlink safety, expanded size limits (1 GiB / 4 GiB), required audio presence, No Video enforcement, and official `osu.ppy.sh` beatmap checksum verification for legacy/stale Set IDs.
- **💾 Crash-Safe Job Resume & Staging Cleanup**: Persists job state in pure-Rust ACID **`redb`** (`jobs.redb`) under `%LOCALAPPDATA%/OsuLibraryRecovery/jobs`, resumes without redownloading verified packages, preserves conflicting files, and safely cleans only finished staging folders.
- **🚀 Safe Client Handoff & Read-Only Import Verification**: Hands off `.osz` packages to osu!lazer or copies them to osu! Stable `Songs/` (with SHA-256 conflict safety and pre-flight target checks), plus read-only **Verify imports** (`SubmittedToClient` → `ImportVerified`).
- **⚙️ Non-Secret Settings Persistence**: Automatically remembers UI preferences in `settings.json` between sessions without ever storing OAuth client secrets or tokens.

---

## 📁 Workspace Structure

```text
Osu! Library Recovery/
├── assets/                   # Embedded PNG logo & multi-resolution ICO (16–256 px)
├── crates/
│   ├── recovery-core/        # Domain models, .osu metadata parser, filter/sort/dedup, path safety
│   ├── recovery-osu-api/     # OAuth v2 & public osu! discovery client + replay checksum lookup
│   ├── recovery-local/       # Read-only osu!lazer/Stable scanners, storage.ini locator, artefacts
│   ├── recovery-packaging/   # Manifest JSON v1, CSV (formula-safe), reports & ZIP bundle writer
│   ├── recovery-import/      # Safe osu!lazer/Stable handoff adapters & read-only import verifier
│   ├── recovery-downloads/   # Providers, byte-range downloader, archive validator, redb store, queue
│   └── recovery-app/         # Native egui/eframe desktop UI, lazy covers, settings persistence
├── .github/                  # CI/CD workflows (Windows & Linux) and issue templates
├── Cargo.toml                # Cargo workspace manifest
├── publish-portable.bat      # Windows single-file Release build script
├── publish-linux.sh          # Linux single-file Release build script
├── CONTRIBUTING.md           # Contributor safety rules and workflow
├── SECURITY.md               # Security & privacy policy
├── CODE_OF_CONDUCT.md        # Community standards
├── CHANGELOG.md              # Version history
├── ROADMAP.md                # Delivery progress & Phase G notes
├── Osu.md                    # Original Product Requirements Document (PRD)
└── LICENSE                   # MIT License
```

---

## 🚀 Build, Test & Run

### Prerequisites
- [Rust stable toolchain](https://rustup.rs/) (`rustc`, `cargo`)
- On Linux: `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev`

### Run Automated Tests
```bash
cargo test --workspace --release
```

### Launch Desktop Application
```bash
cargo run --release --bin Osu_Library_Recovery
```

### Build Single-File Portable Executable

**Windows (`win-x64`):**
```powershell
.\publish-portable.bat
# Output: publish\Osu_Library_Recovery\Osu_Library_Recovery.exe
```

**Linux (`x86_64`):**
```bash
./publish-linux.sh
# Output: publish/Osu_Library_Recovery_Linux/Osu_Library_Recovery
```

---

## 🛡️ Safety & Privacy Principles

- **Never Modifies Live osu!lazer Store**: `client.realm`, `storage.ini`, and `files/` are strictly read-only.
- **Isolated Staging**: All downloads, temporary files, and `jobs.redb` are stored outside live osu! directories with symlink/junction boundary checks.
- **No Telemetry & No Stored Secrets**: Zero analytics; OAuth client secrets are kept in memory only and never written to `settings.json`, logs, or manifests.

---

## 📜 License

Licensed under the [MIT License](LICENSE). Built by **TakanashiHaryth**.
