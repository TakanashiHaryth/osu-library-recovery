<div align="center">

<img src="https://media.tenor.com/EEbyku4nU8gAAAAi/rimuru-spin.gif" width="170" alt="Rimuru spinning" />
<img src="https://media1.tenor.com/m/ajHV0O5APUMAAAAC/rimuru-rimuru-tempest.gif" width="170" alt="Rimuru Tempest animation" />
<img src="https://media1.tenor.com/m/T6cnb8csQAMAAAAC/%E3%81%A1%E3%82%87%E3%81%93%E3%81%88%E3%81%84-chocoeiru.gif" width="170" alt="Anime character animation" />

<br /><br />

<img src="https://readme-typing-svg.herokuapp.com?font=Orbitron&amp;weight=700&amp;size=28&amp;duration=3200&amp;pause=900&amp;color=FF66AA&amp;center=true&amp;vCenter=true&amp;width=760&amp;height=65&amp;lines=osu!+Library+Recovery;Discover.+Review.+Validate.+Restore.;100%25+Pure+Rust+for+osu!lazer+and+Stable." width="760" alt="osu! Library Recovery animated introduction" />

# 🌸 osu! Library Recovery

### 🦀 100% Pure Rust · 🔍 Account Discovery · 🛡️ Read-Only Safety · 📦 ZIP Bundling · 🚀 osu!lazer &amp; Stable

<p>
  <img src="https://img.shields.io/badge/Rust-2024_Edition-DEA584?style=for-the-badge&amp;logo=rust&amp;logoColor=black" alt="Rust 2024 Edition" />
  <img src="https://img.shields.io/badge/egui_%2F_eframe-0.31-8B5CF6?style=for-the-badge" alt="egui eframe 0.31" />
  <img src="https://img.shields.io/badge/osu!-lazer%20%7C%20Stable-FF66AA?style=for-the-badge&amp;logo=osu&amp;logoColor=white" alt="osu!lazer and osu! Stable" />
  <img src="https://img.shields.io/badge/Tokio-Async-24292F?style=for-the-badge" alt="Tokio Async" />
  <img src="https://img.shields.io/badge/redb-ACID_Store-52D6A0?style=for-the-badge" alt="redb ACID Store" />
  <img src="https://img.shields.io/badge/Platform-Windows_%7C_Linux-0078D4?style=for-the-badge&amp;logo=linux&amp;logoColor=white" alt="Windows and Linux" />
</p>

<p>
  <img src="https://img.shields.io/badge/Release-v3.0.0-FF66AA?style=flat-square" alt="Release v3.0.0" />
  <img src="https://img.shields.io/badge/Status-Stable_Release-8B5CF6?style=flat-square" alt="Stable Release" />
  <img src="https://img.shields.io/badge/Tested_on-Windows_11_x64-0078D4?style=flat-square" alt="Tested on Windows 11 x64" />
  <img src="https://img.shields.io/badge/Release_tests-15_passing-52D6A0?style=flat-square" alt="15 passing Release tests" />
  <img src="https://img.shields.io/badge/Portable_exe-11.13_MB-FF5C9D?style=flat-square" alt="Portable exe 11.13 MB" />
  <img src="https://img.shields.io/badge/Database_Safety-Read_Only-79A8FF?style=flat-square" alt="Read-Only Database Safety" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-8B5CF6?style=flat-square" alt="MIT License" /></a>
</p>

[Get started](#installation) · [Client support](#client-support) · [Stack migration](#stack-migration) · [Recovery modes](#recovery-modes) · [Contributing](#contributing)

</div>

---

> Current status: **Release v3.0.0 (100% Pure Rust + egui).** Validated locally on Windows x64 with **15 passing Release tests** and an **11.13 MB** standalone portable executable. See [BETA-VALIDATION.md](BETA-VALIDATION.md) for test evidence and scope.

> [!IMPORTANT]
> **osu! Library Recovery** is an independent open-source community project. It is not affiliated with, endorsed by, or presented as an official product of osu! or ppy Pty Ltd.

---

## 🌌 About osu! Library Recovery

A fast, safe, open-source desktop recovery workspace written in **100% pure Rust** (`egui` / `eframe` + `tokio` + `reqwest` + `redb`) for **osu!lazer** and **osu! (Stable)** players on **Windows** and **Linux**.

It helps players rebuild a playable beatmap library after an OS reinstall, corrupted database, failed storage migration, or missing local records — while guaranteeing **zero direct writes** to osu!lazer's live `client.realm` database or content-addressed `files/` storage.

```text
╭──────────────────────────────────────────╮
│       OSU! LIBRARY RECOVERY WORKSPACE    │
├──────────────────────────────────────────┤
│  100% Pure Rust native binary (11.13 MB) │
│  osu!lazer & osu! (Stable) support       │
│  Strictly read-only live storage scans   │
│  HTTP Byte-Range resume & mirror fallback│
│  ZIP / CRC32 / SHA-256 / checksum checks │
│  Crash-safe redb ACID job persistence    │
╰──────────────────────────────────────────╯
```

Local Release validation records **15 passing tests** (unit + local HTTP integration tests) with **0 compiler warnings**, covering byte-range resume (`206 Partial Content`), `404`/`429` provider fallback, legacy ID-less checksum verification, and `OsuApiClient` pagination loop guards. See [BETA-VALIDATION.md](BETA-VALIDATION.md) for full details.

---

## ✨ Main Features

<table>
<tr>
<td width="50%" valign="top">

### 🔍 Discovery & Local Scanning

- Discover beatmaps by osu! username or user ID
- Public profile fallback + optional OAuth v2 API
- Read-only osu!lazer (`files/`, `client.realm`) scan
- Read-only osu! (Stable) `Songs/` folder scan
- Import `.json` manifests, `.osr` replays, `.log`, `.osz`

</td>
<td width="50%" valign="top">

### 🎯 Review, Filter & Selection

- Virtualized table for 10,000+ beatmap sets
- Lazy LRU cover art thumbnails (max 500 cached)
- 3-way game presence filter (All / In osu! / Missing)
- Search by title, artist, mapper, or set ID
- Per-map variant toggle (**Auto / No Video / Full**)

</td>
</tr>
<tr>
<td width="50%" valign="top">

### 📦 Packaging & Smart Downloads

- Local-first packaging from readable `Songs/` & `.osz`
- Local video stripping for **No Video** builds
- **Mino (`catboy.best`)** + custom HTTPS mirrors
- HTTP `Range` byte-range resume & 30s stall timeout
- Live `MB` / `%` / speed display & 1–6 parallel workers

</td>
<td width="50%" valign="top">

### 🛡️ Integrity, Resume & Safe Handoff

- ZIP header, CRC32, path-traversal & size checks
- Official `osu.ppy.sh` checksum match for legacy IDs
- Pure-Rust `redb` ACID job store for safe resume
- Safe osu!lazer / Stable handoff + read-only verification
- Export JSON (v1 schema) & formula-safe CSV manifests

</td>
</tr>
</table>

---

## 🔄 Recovery Workflow

```text
╭──────────────────────────────────────────╮
│   osu! Account / Local Files / Artefacts │
│  (OAuth v2, Public API, Songs/, logs)    │
╰────────────────────┬─────────────────────╯
                     │ Read-only discovery & deduplication
                     ▼
╭──────────────────────────────────────────╮
│          osu! Library Recovery           │
│     Pure Rust · egui · tokio · redb      │
╰────────────────────┬─────────────────────╯
                     │ Validate ZIP, CRC32, SHA-256 & audio
                     ▼
╭──────────────────────────────────────────╮
│     Verified .osz / ZIP / Client Handoff │
│   Download Folder · ZIP · lazer · Stable │
╰──────────────────────────────────────────╯
```

1. Enter an osu! username or user ID (or scan local game folders / import `.json`, `.osr`, `.log`, `.osz` evidence).
2. Click **Refresh library** to compare discovered beatmaps against your live osu!lazer or osu! (Stable) files in read-only mode.
3. Filter, sort, and select the beatmaps you want to recover — optionally toggling **No Video** or **Full** per map.
4. Choose your output mode (**Download to folder**, **ZIP recovery bundle**, **Auto-import**, or **Manifest only**) and click **Start recovery**.
5. Monitor live progress (`MB`, `%`, `KB/s`–`MB/s`), pause/resume safely via `jobs.redb`, and optionally run **Verify imports** after handing off to your client.

---

<a id="stack-migration"></a>

## 🧰 Technology Stack

| Technology | Purpose |
| --- | --- |
| Rust (2024 edition) | Native zero-runtime core libraries and executable |
| `eframe` / `egui` 0.31 | Immediate-mode GPU-accelerated desktop UI (`glow` OpenGL) |
| `tokio` | Multi-threaded async runtime, bounded workers & instant cancellation |
| `reqwest` 0.12 | Streaming HTTP client (`native-tls` on Windows, `rustls` on Linux) |
| `redb` | Pure-Rust ACID B-tree embedded database for crash-safe job persistence |
| `zip` + `crc32fast` + `sha2` + `md-5` | Pure-Rust `.osz`/ZIP packaging, CRC32 validation & cryptographic hashing |
| `rfd` + `image` | Native OS file/folder pickers and lazy cover art decoding |

### 🔄 Stack Migration: Before (C# / .NET 10) vs After (Pure Rust v3.0.0)

In **v3.0.0**, the entire workspace was rewritten from C# / .NET 10 / Avalonia UI into **100% pure Rust** with full feature parity:

| Layer / Metric | Before — C# / .NET (`v2.x`) | After — Pure Rust (`v3.0.0`) | Impact |
| --- | --- | --- | --- |
| **Language & Runtime** | C# 14 on .NET 10 LTS (embedded CLR) | Rust (2024 edition), native binary | Zero runtime bundle, instant cold start |
| **Desktop UI** | Avalonia UI 12.x (XAML + MVVM + Skia) | `egui` / `eframe` 0.31 (`glow` OpenGL) | Fixed-column virtualized rows for 10,000+ maps |
| **Async & Concurrency** | `Task` / `Parallel.ForEachAsync` | `tokio` runtime + `Semaphore` | Low-overhead streaming & instant cancellation |
| **HTTP & TLS** | `System.Net.Http.HttpClient` | `reqwest` (`native-tls` Win / `rustls` Linux) | Native OS TLS on Windows, zero OpenSSL C deps |
| **Job Persistence** | `Microsoft.Data.Sqlite` (`jobs.sqlite3`) | Pure-Rust **`redb`** (`jobs.redb`, ACID) | Crash-safe transactional store without `sqlite3.c` |
| **Windows Portable `.exe`** | **50.79 MB** (single-file self-contained) | **11.13 MB** (LTO + stripped + `.ico`) | **~78% smaller** |
| **Windows Portable `.zip`** | **45.27 MB** | **5.99 MB** | **~87% smaller** |
| **Release Test Suite** | ~3.0 s (`vstest` / xUnit) | **0.74 s** (`cargo test --workspace --release`) | **~4× faster** (incl. live local HTTP servers) |

---

## 📋 Requirements

### Running the portable app (End Users)

- **Windows 10 / 11 (x64)** — no `.NET`, no Visual C++ redistributable, and no Rust installation required. Just extract and run `Osu_Library_Recovery.exe`.
- Optional: **osu!lazer** or **osu! (Stable)** installed locally if you want game-presence comparison, local-first repackaging, or Auto-Import handoff. Storage directories are auto-detected (including osu!lazer's `storage.ini`) with manual folder override support.

### Building from source (Developers)

- [Rust stable toolchain](https://rustup.rs/) (`rustc`, `cargo`, edition 2024; validated with Rust `1.101.0`).
- **Windows**: MSVC Build Tools *or* WinLibs MinGW-w64 (`x86_64-pc-windows-gnu` with `gcc`, `dlltool`, `windres`).
- **Linux**: `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev`.

---

<a id="client-support"></a>

## 🎵 osu! Client & Platform Support

Status below describes **this project's validated scope** across osu! clients and operating systems.

| Client / Platform | Environment | Project support |
| --- | --- | --- |
| **osu!lazer** | Windows 10/11 x64 | ✅ Supported & validated (read-only scan + handoff + verify) |
| **osu! (Stable)** | Windows 10/11 x64 | ✅ Supported & validated (read-only `Songs/` scan + safe copy) |
| **osu!lazer** | Linux x86_64 | 🧪 Build script & CI included; desktop runtime community-tested |
| **osu! (Stable)** | Linux (Wine / Proton) | 🧪 Manual `Songs/` folder selection supported; unverified |
| **osu!lazer** | macOS | 🧪 Unverified; not officially packaged yet |
| **osu!lazer mobile** | Android / iOS | ❌ Not supported; desktop recovery workspace only |

An unverified environment has not been proven to work or fail. Future platform testing is tracked in [ROADMAP.md](ROADMAP.md).

---

<a id="installation"></a>

## 🚀 Installation

### Option 1 — Portable Windows Release (Recommended)

1. Download `Osu_Library_Recovery-win-x64.zip` and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/TakanashiHaryth/osu-library-recovery/releases).
2. *(Optional)* Verify the archive checksum in PowerShell:

```powershell
Get-FileHash -Algorithm SHA256 .\Osu_Library_Recovery-win-x64.zip
```

3. Extract the ZIP archive anywhere (outside your live osu! folders) and double-click **`Osu_Library_Recovery.exe`**.

### Option 2 — Build from source

Clone the repository and build with Cargo:

```powershell
git clone https://github.com/TakanashiHaryth/osu-library-recovery.git
cd osu-library-recovery
cargo test --workspace --release
cargo run --release --bin Osu_Library_Recovery
```

### Build a standalone portable package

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

## 🧭 First Use

1. Launch **osu! Library Recovery** and enter your osu! username or numeric user ID under **01 / Find your maps**, then click **Discover library**.
2. *(Optional)* Expand **API credentials (optional)** to add osu! OAuth v2 Client ID & Secret for `recent` score merging and `.osr` replay checksum resolution. Secrets stay in memory only and are never written to disk.
3. Choose **osu!lazer** or **osu! (Stable)** under **Game & Local Files**, verify the detected storage folder, and click **Refresh library** to check which maps are already present on disk.
4. Select your missing maps (or click **Select missing**), choose **Save as** + **Package** (`Full (with Video)` or `No Video`), and click **Start recovery ->**.

---

<a id="recovery-modes"></a>

## 🛡️ Recovery Modes, Mirrors & Settings

| Save as mode | Behavior |
| --- | --- |
| **Download to folder** | Saves verified `.osz` archives plus JSON/CSV/TXT manifests to your chosen output folder |
| **ZIP recovery bundle** | Packs all verified `.osz` files and recovery reports into a single portable `.zip` archive |
| **Auto-import to osu!lazer** | Runs pre-flight client checks and hands verified `.osz` files to osu!lazer without touching `client.realm` |
| **Auto-import to osu! (Stable)** | Copies verified `.osz` files into `Songs/` with SHA-256 conflict protection (never overwrites differing files) |
| **Manifest only (no downloads)** | Exports your discovered & filtered library metadata (`.json`, `.csv`, `.txt`) without downloading maps |

<details>
<summary><strong>View download mirrors, variant rules, evidence formats &amp; local data paths</strong></summary>

| Feature | Details |
| --- | --- |
| **Default mirror** | Mino (`catboy.best`) with automatic retry on `429` / transient errors and 30s stall timeout |
| **Custom HTTPS mirror** | Optional URL template (`https://mirror.example/d/{id}`) + optional No Video template; falls back automatically |
| **Parallel workers** | Configurable `1–6` concurrent downloads (default `3`), persisted in `settings.json` |
| **Variant resolution** | Per-map override (**Auto / No Video / Full**) overrides the global Package selector |
| **Evidence import** | `.json` (schema v1 & legacy), `.osr` (replay checksum lookup), `.log`, and local `.osz` archives |
| **Workspace settings** | `%LOCALAPPDATA%\OsuLibraryRecovery\settings.json` (non-secret UI preferences only) |
| **Job persistence** | `%LOCALAPPDATA%\OsuLibraryRecovery\jobs\jobs.redb` (pure-Rust ACID store for pause/resume) |
| **Staging directory** | `%LOCALAPPDATA%\OsuLibraryRecovery\staging` (cleanable via **Clean finished staging**) |

</details>

---

## 🔐 Security and Privacy

- **Strictly read-only live game storage**: `client.realm`, `storage.ini`, and osu!lazer's hashed `files/` directory are never modified directly.
- **Boundary & traversal protection**: All output paths, ZIP entries, and staging directories reject path traversal (`..`), drive prefixes, and symlink/junction escapes into live osu! folders.
- **No telemetry & no stored secrets**: Zero analytics or tracking. OAuth Client ID and Client Secret are never written to `settings.json`, logs, reports, or manifests.
- **Formula-safe CSV exports**: Leading formula characters (`=`, `+`, `-`, `@`) are neutralized when exporting CSV manifests.

See [SECURITY.md](SECURITY.md) for the full security policy and vulnerability disclosure process.

---

## 🔧 Troubleshooting and Maintenance

| Symptom | Check |
| --- | --- |
| Download speed feels slow | Mirror throughput varies by edge cache; try adjusting **Parallel downloads (1–6)** or switching to a **Custom HTTPS mirror** |
| Auto-Import refuses to start | Confirm osu!lazer / osu! (Stable) path under **Local recovery**, or switch **Save as** to **Download to folder** |
| Recovery interrupted mid-queue | Reopen the app and click **Resume recovery** under **Jobs & Staging** — verified `.osz` files are not redownloaded |
| Staging cache growing large | Click **Clean finished staging** to remove completed staging folders while preserving unfinished jobs |
| Windows SmartScreen warning | Unsigned open-source portable binary — verify the SHA-256 hash against `SHA256SUMS.txt` or build from source |
| Map marked failed / unavailable | Hover the red status pill for the exact reason (e.g., DMCA/404, invalid ZIP, or checksum mismatch) and use **Retry failed** |

---

<a id="documentation"></a>

## 📚 Documentation

| Document | Contents |
| --- | --- |
| [Validation record](BETA-VALIDATION.md) | Release v3.0.0 test evidence, binary metrics, and historical C# validation |
| [Changelog](CHANGELOG.md) | Version history (`v1.0.0` → `v2.0.0` → `v3.0.0` Rust rewrite) |
| [Roadmap](ROADMAP.md) | Completed milestones and future platform/feature plans |
| [Contributing guide](CONTRIBUTING.md) | Contributor safety invariants, coding guidelines, and PR workflow |
| [Security policy](SECURITY.md) | Data-handling boundaries and vulnerability reporting |
| [Code of conduct](CODE_OF_CONDUCT.md) | Community standards and expectations |
| [Product spec](Osu.md) | Original Product Requirements Document (PRD) |

---

## 📁 Project Structure

```text
osu-library-recovery/
├── assets/                   # Embedded PNG icon & multi-resolution Windows ICO
├── crates/
│   ├── recovery-core/        # Models, .osu metadata parser, filter/sort/dedup, path safety
│   ├── recovery-osu-api/     # OAuth v2 & public osu! discovery client + replay checksum lookup
│   ├── recovery-local/       # Read-only osu!lazer/Stable scanners, storage.ini locator, artefacts
│   ├── recovery-packaging/   # Manifest JSON v1, formula-safe CSV, reports & ZIP writer
│   ├── recovery-import/      # Safe osu!lazer/Stable handoff adapters & read-only verifier
│   ├── recovery-downloads/   # Providers, byte-range downloader, validator, redb store, queue
│   └── recovery-app/         # Native egui/eframe desktop UI, lazy covers, settings store
├── .github/                  # CI workflows (Windows & Linux) and issue templates
├── Cargo.toml                # Rust workspace manifest (v3.0.0)
├── Cargo.lock                # Locked dependency versions
├── publish-portable.bat      # Windows single-file Release build script
├── publish-linux.sh          # Linux single-file Release build script
├── BETA-VALIDATION.md
├── CHANGELOG.md
├── ROADMAP.md
├── CONTRIBUTING.md
├── SECURITY.md
├── CODE_OF_CONDUCT.md
├── LICENSE
└── README.md
```

---

## 📊 Development Status

| Area | Recorded status |
| --- | --- |
| Pure Rust + `egui` v3.0.0 rewrite | Complete across all 7 workspace crates (0 compiler warnings) |
| Windows x64 portable release | Verified (`11.13 MB` `.exe`, `5.99 MB` `.zip`, SHA-256 published) |
| Automated Release test suite | 15/15 passing (unit + live local HTTP & OsuApi integration tests) |
| Read-only osu!lazer & Stable scans | Validated with real local libraries and online accounts |
| Byte-range resume & mirror fallback | Validated against local `206`, `404`, and `429` HTTP test servers |
| Crash-safe `redb` job resume | Validated across restarts without duplicate downloads |
| Linux & macOS desktop validation | Build scripts & GitHub Actions CI ready; macOS pending verification |

<a id="development-and-validation"></a>

## 🧪 Development and Validation

Run these commands from a source checkout:

<details>
<summary><strong>Test suite, crate checks &amp; portable build commands</strong></summary>

```powershell
# Run the full Release test suite (unit + local HTTP + OsuApi integration tests)
cargo test --workspace --release

# Run specific integration test suites
cargo test -p recovery-downloads --test http_integration_tests --release
cargo test -p recovery-osu-api --test api_integration_tests --release
cargo test -p recovery-app --release

# Build optimized standalone Windows portable binary
.\publish-portable.bat
```

</details>

The automated suite validates path-traversal/symlink boundaries, read-only scanning, CSV formula sanitization, ZIP/CRC32/audio/No Video integrity, official HTTP checksum verification for legacy ID-less archives, HTTP `206 Partial Content` resume, `404`/`429` provider fallback, live single-map byte progress + speed reporting, `OsuApiClient` OAuth & repeated-page pagination guards, `redb` job resume, and non-secret `settings.json` persistence.

`target/`, `publish/`, `.recovery/`, and personal user files are excluded from Git via [.gitignore](.gitignore).

---

## 🗺️ Development Roadmap

- [x] Rewrite all 7 workspace modules from C#/.NET 10 + Avalonia to 100% Pure Rust + `egui`.
- [x] Implement read-only osu!lazer & osu! (Stable) scanning, artefact recovery, and safe handoff.
- [x] Add HTTP Byte-Range resume, mirror fallback, live throughput telemetry, and `redb` ACID persistence.
- [x] Add local HTTP & `OsuApiClient` integration tests and verify 0-warning Release builds.
- [ ] Validate automated Windows & Linux builds in hosted GitHub Actions CI.
- [ ] Add multi-language UI localization and macOS bundle verification.

See [ROADMAP.md](ROADMAP.md) for detailed milestones and history.

---

<a id="contributing"></a>

## 🤝 Contributing

Bug fixes, documentation improvements, and focused tests are welcome. Please review [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

1. Fork the repository and create a feature or fix branch.
2. Keep changes focused and preserve all read-only live-storage safety invariants.
3. Add or update automated tests whenever behavior changes.
4. Run `cargo test --workspace --release` and verify zero compiler warnings.
5. Open a pull request describing the problem, your changes, and test results.

The project is licensed under the [MIT License](LICENSE).

## 🐛 Bug Reports

Please use the [GitHub Issue Templates](.github/ISSUE_TEMPLATE/bug_report.md) and include:
- Operating system and architecture (e.g., Windows 11 x64, Ubuntu 24.04 x64)
- Target client (**osu!lazer** or **osu! (Stable)**) and app version (`v3.0.0` or commit hash)
- Clear reproduction steps, expected behavior, and actual behavior

> [!CAUTION]
> Keep `client.realm`, `.osr` replays, OAuth Client Secrets, personal tokens, and private logs out of public issue reports.

## 📜 License

MIT License. See [LICENSE](LICENSE).

---

<div align="center">

### Built by TakanashiHaryth

<a href="https://github.com/TakanashiHaryth">
  <img src="https://img.shields.io/badge/GitHub-TakanashiHaryth-181717?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="TakanashiHaryth on GitHub" />
</a>

> “Life is like a GitHub repository. No progress happens until you make a commit.”

</div>

---

<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&amp;color=0:FF66AA,100:8B5CF6&amp;height=120&amp;section=footer" width="100%" alt="osu! pink and violet wave footer" />

### Thanks for visiting osu! Library Recovery.

**Discover · Review · Validate · Restore**

⭐ Star the repository if this tool helps you recover your osu! beatmaps.

</div>
