# Windows beta validation — 26 December 2026

Status: Rewritten to **100% Pure Rust (`egui` / `eframe` + `tokio` + `redb`) v3.0.0** with full feature parity. All Rust Release unit, integration, and local HTTP mock tests pass; Windows portable single-file `.exe` is 11.12 MB (ZIP 5.98 MB). Historical C#/.NET validation evidence from October–November 2026 is preserved below.

## Pure Rust + egui v3.0.0 rewrite validation — 25–26 December 2026

- Rewrote the 7-project C#/.NET + Avalonia workspace into a 7-crate Cargo workspace (`recovery-core`, `recovery-osu-api`, `recovery-local`, `recovery-packaging`, `recovery-import`, `recovery-downloads`, `recovery-app`) targeting Rust 2024 edition (`x86_64-pc-windows-gnu` on Windows, `rustls` on Linux).
- Replaced SQLite with pure-Rust ACID transactional **`redb`** (`jobs.redb`) so builds require zero C SQLite compilation while retaining crash-safe item-level resume and finished-only staging cleanup.
- Embedded the multi-resolution Windows `.ico` (16–256 px) directly into the release binary via `build.rs` (`windres`) with `windows_subsystem = "windows"`.
- Added local `tokio::net::TcpListener` HTTP integration tests proving:
  - **HTTP Byte-Range Resume (`206 Partial Content`)**: mid-transfer connection drop resumes from exact byte offset via `Range: bytes=<cut>-` and yields a byte-identical CRC32 + SHA-256 validated `.osz`.
  - **Provider fallback & 429 retry**: primary HTTP 404 falls back automatically to secondary provider; HTTP 429 respects `Retry-After` and succeeds on retry.
  - **Legacy ID-less official checksum proof**: downloads without BeatmapSetID pass only when every beatmap MD5 matches the official set metadata JSON; mismatched checksums are rejected with no files kept.
  - **Live single-map byte progress & speed**: `RecoveryQueueManager` streams intermediate percentage (`0 < % < 100`) and live `bytes_per_second > 0` updates during download.
  - **`OsuApiClient` OAuth & loop protection**: authenticates via `oauth/token`, stops cleanly on repeated `most_played` pages without double-counting plays, and resolves beatmap checksums only when authenticated.
- Core/unit tests additionally cover `.osu` parsing, deduplication, 3-way game-presence filtering, HTML/video/CRC/path-traversal archive rejection, local **No Video** packaging from Stable `Songs/` folders and local `.osz` archives without network, Stable SHA-256 conflict preservation, read-only `verify_submitted_sets` (`ImportVerified`) for both Stable and lazer, `redb` job resume + finished staging cleanup, and non-secret `settings.json` persistence.
- Portable Windows Release binary (`publish/Osu_Library_Recovery/Osu_Library_Recovery.exe`): **11.12 MB** (down from 50.79 MB in C#/.NET, ~78% smaller); ZIP archive (`publish/Osu_Library_Recovery-win-x64.zip`): **5.98 MB** (down from 45.27 MB, ~87% smaller).
- Remaining manual checks: end-to-end interactive desktop pass on the Rust `egui` UI, real Linux desktop pass (Wayland/X11/Flatpak/Wine), and Phase G (optional Realm backup asset reader).

---

## Historical C#/.NET validation — 3 November 2026

Status (historical): username discovery through a real package download worked with Mino (catboy.best), selected by the user on 27 October. Local recovery through osu!lazer gameplay was validated on synthetic data on 26 October.

## Remaining download failures and English UI — 3 November, latest preview

- Read the user's latest folder report: 30 selected, 26 completed, four failed. Sets 2292568 and 2184780 failed with truncated archive entries; separate fresh downloads passed all archive checks. The downloader now retries that specific validation failure up to three times, without accepting incomplete files. Tests cover recovery on retry and repeated truncation with no output/temporary files retained.
- Set 18260 contains four ID-less beatmaps and one Taiko difficulty with embedded Set ID 60284. All five raw beatmap MD5 values match the official metadata for requested set 18260. Official checksum verification now handles inconsistent positive IDs as well as missing IDs, requiring every difficulty to match. Unverified extra files remain rejected. The actual package passed the updated production validator; SHA-256 `e20a7a9d758fccb2ab7feb432734cd644e3a6f317243ef9ebe7b232f2c4a5292`.
- The reported Rosa Walton map is 2222398 in the report and UI (the user's typed ID was 2222388). Its response advertises 22,815,022 bytes but repeatedly ends at 7,340,032 bytes. Ordinary, no-cache-header and fresh-query requests failed the same way. No alternate mirror or partial package was used. This remains a delivery failure on the tested Mino/network path; its precise upstream cause is unverified.
- All game-presence UI strings are now English: All maps / Already in osu! / Not yet in osu!, row labels and scan messages. The heading shows visible/total maps; the not-confirmed tooltip now describes game-file evidence rather than package availability. Native inspection of the English production view at 1100 × 720 confirmed two not-found fixtures, legible labels, failure text and recovery controls. Existing user app was not edited or closed.
- **101 Release tests passed**, including stale positive ID proof/rejection, transient/persistent truncated entries, and visible-count updates. No actual client handoff or gameplay was attempted for these four maps in this revision. Private download evidence is in `.recovery/download-failures-20261103/artifacts`.

Current Windows preview: `publish/recovery-preview-20261103-download-fixes-en`, distributed as `publish/recovery-preview-20261103-download-fixes-en.zip`.

## Three-way presence filtering — 3 November, earlier preview

- The main combo now contains exactly Semua map / Sudah ada di osu! / Belum ada di osu!. Selecting either presence option automatically rescans the chosen game folder. The list itself changes, hidden rows are deselected, and switching paths invalidates the comparison. Refresh library repeats the scan after imports/removals.
- Recovered packages outside game storage remain in Belum ada di osu!. Recovery-result filtering is separate under More filters. Current file presence is not inferred from saved import status or manifests.
- Native Windows inspection of the production view at 1100 × 720 showed three total fixtures, one present game-file fixture, and two not-found fixtures, including a recovered-package fixture outside game storage. Hidden selections were cleared. The separate recovery filter and minimum-plays control fit without horizontal scrolling. Only the isolated test window was closed; the user's preview was untouched.
- Five real ID-less beatmap files from sets 1785 and 47887 were copied into an isolated lazer-style hashed files tree. A live official-checksum lookup matched them to the two catalog sets with zero warnings. No real game/storage was modified or opened. Evidence: `.recovery/game-presence-20261103/run/verified.json`.
- **97 Release tests passed**. Additional regressions prove legacy hashed files require exact official checksums, reject title-only matches, and remain unconfirmed when official metadata is unavailable. Existing regressions cover automatic refresh after file removal and clearing hidden selections.
- Limit: this detects readable set-level beatmap files, not complete assets or indexed import. Unreadable files and legacy maps whose official metadata cannot be matched can remain unconfirmed.

Earlier preview: `publish/recovery-preview-20261103-game-presence.zip`; superseded by the English download-fixes preview above.

## Legacy failures and initial game-file filtering — 3 November, earlier preview

- Investigated user-reported auto-import failures for sets **1785** and **47887**. Mino returned HTTP 200 with archives of 19,443,519 and 6,805,564 bytes. All five `.osu` files across these packages omit both BeatmapSetID and BeatmapID, so the previous identity rule rejected them before client handoff. This was a validation failure after a successful transfer.
- Downloaded the public metadata pages for those exact sets from `https://osu.ppy.sh/beatmapsets/{id}`. The MD5 checksums of every archived beatmap matched the official set's checksum list. The new fallback accepts ID-less archives only after this independent match; an explicit wrong Set ID, unlisted beatmap, wrong official set or unavailable proof still fails. Audio, video-variant, archive CRC and path checks remain in force.
- Re-ran the actual packages through the production validator and AutoImport queue with a recording handoff. Both reached SubmittedToClient with zero failures in the simulated handoff. No real game was opened and these two maps were not independently played in this revision. Full archive SHA-256: 1785 `42017c39c9879a927e246e29c0425e7bdb5c50160033602d52c88f5491437963`; 47887 `c81ed40b7dea3052ebbe30de5a48798f29da7fc1303664f4e3b6425b7f7ef58c`. Private evidence is in `.recovery/failure-check-20261103/artifacts`.
- Added Check game files beside search. Select the correct target game/storage path, scan, choose Needs recovery, then Select needed. This replaces the whole selection, including hidden choices. Filters also expose Game files found, Recovered this job and Failed/unavailable; failure details are visible below the map title.
- A game-file flag is set only by a current scan of readable `.osu` metadata, never by package import, a saved manifest, Realm text references or a successful download. Changing the source path invalidates comparison. This is set-level file evidence, not proof of indexed import, all difficulties or complete audio/assets. Old files lacking Set IDs can remain unmatched to online sets; files unavailable to the scan cannot be conclusively declared absent. Recovered this job is distinct from game-file presence.
- Native Windows check at 1100 × 720 used the production view with isolated fixtures: Check game files found one set; Needs recovery excluded that set and a recovered-package fixture; Select needed reduced three selected maps to the one eligible map. The failure message and new controls fit without horizontal scrolling. The user's running preview was left untouched.
- **94 Release tests passed**. New regressions cover both download variants, official checksum reuse during queue validation, wrong-set/checksum/extra-map rejection, metadata failure, fresh scans, scan invalidation, and clearing hidden selections. A row snapshot prevents queued progress callbacks from enumerating a list being rebuilt after recovery.

Earlier preview: `publish/recovery-preview-20261103-library-filter.zip`; superseded by the three-way presence preview above.

## UI and cancellation/resume verification — 1 November

- Native inspection of the published workspace discovered 290 account candidates and confirmed selection highlighting, Clear and disabled Start with zero selected maps.
- The production MainWindow was also hosted with isolated display fixtures at its exact 1100 × 720 minimum size. The map list, search, counts, output settings, Mino disclosure and Start remained visible; long titles truncated inside their column. Synthetic failed and completed states displayed distinct labels and colors. This host used the production view and view-model, not a separate UI implementation.
- Found and fixed a real filter layout defect: a 450-pixel content panel exceeded the Fluent flyout's usable width, clipping Minimum plays and adding horizontal scrolling. Reduced content width to 400 and allowed the numeric control to shrink. Native reinspection showed both spinner buttons fully visible and no horizontal scrollbar. Setting Minimum plays to 1 hid the zero-play fixtures; Reset restored the rows and value 0. Search also selected the completed display fixture successfully.
- A separate-process live download check used the production downloader, queue, SQLite store and MainWindowViewModel with isolated jobs/output. Set 1011011 completed; cancellation through the view-model occurred during the live body for set 2298154 at about 0.024%. The partial temporary file was removed, one completed package and one cancelled item were persisted, and the job remained resumable.
- A fresh process resumed the saved job. HTTP request tracking allowed only `/d/2298154`: set 1011011 was reused with identical SHA-256 and unchanged output modification time. A deliberately conflicting synthetic destination was preserved byte-for-byte, the second validated package stayed staged and the conflict was reported as failed.
- After preserving the synthetic conflict under a separate filename, another fresh process resumed successfully with **zero HTTP requests**. Both packages were completed, the job was no longer pending, and the original output hash/time and conflict sentinel were unchanged. Final package hashes matched the earlier known Full downloads. Evidence is retained under ignored `.recovery/cancel-resume-20261101/run/{interrupt,conflict,finish}.json`.
- Added an automated regression using the generated desktop Start/Cancel/Resume commands against a paused HTTP stream. It checks controls while running, partial cleanup, persisted states, reuse of completed output and restored controls. **86 Release tests passed, zero failed/skipped.** The live cancellation trigger was programmatic through the production view-model; it was not a manually timed native Cancel click. This was graceful cancellation, not a forced process crash or network outage.
- The user subsequently reported that the recovered maps could be played without errors. This is user-reported gameplay evidence; the number individually played was not specified.

The 1 November preview was `publish/recovery-preview-20261101-verified`, distributed as `publish/recovery-preview-20261101-verified.zip`.

## Workspace refresh — 28 October

- Replaced the long setup sidebar with account discovery, a target-game selector and optional local recovery. Output settings, Mino disclosure and Start/Cancel stay below the list.
- Removed the table's 1,040-pixel minimum width and horizontal scrolling. Title, artist, ID and mapper share a flexible column; difficulty, local source and estimated date details remain in tooltips. Advanced filters open in a flyout so they do not shrink the list.
- Added selected-row highlighting, distinct completed/error badges, per-map failure tooltips, empty-search guidance and a Start button that follows selection and busy state. Submitted-to-client labels still do not imply verified import.
- Release tests: **85 passed, zero failed/skipped**. New checks cover selection/busy notifications, hidden selections, empty-search reset and recovery labels/error details. The final self-contained win-x64 build compiled successfully.
- Native inspection covered the refreshed initial window at 1,400 × 880. Further input checks were interrupted by user-input/minimization guards and were left for later; the final filter flyout, populated rows and smaller-window layout have not been visually verified in this revision. Prior native recovery checks below describe the earlier layout.
- The user reported **20/20 downloads successful**, but has not yet imported/played those maps. This is user-reported batch evidence, separate from the earlier isolated gameplay test.

The 28 October preview was `publish/recovery-preview-20261028-ui-final`, distributed as `publish/recovery-preview-20261028-ui.zip`. Its pending small-window/filter checks are covered by the 1 November checks above.

## Provider removal and account recovery — 27 October

- Removed the former provider's URL, request path, checkbox and view-model setting. Mino is named in the recovery panel; account discovery continues to use osu! services. No fallback to the former provider runs.
- The user selected Mino after being told it is another third-party mirror. This is a local preview configuration, not completion of the public plugin-distribution work in the PRD.
- Native UI test: entered the user's account name, discovered 290 candidates, cleared the selection, selected one map and ran folder recovery. Set 2298154 produced a validated 15,221,754-byte package, with one video file, and the UI reported one saved package with zero failures. The output was isolated under `.recovery/live-account-validation-20261027`; the game library was not imported into or modified by this test.
- Production downloader tests against Mino for set 1011011 accepted Full and No Video packages, each 8,364,000 bytes with SHA-256 `5ad9dda93befc2d8033c9e1eee3951b26cd48ce7720ef90e09926ede8a9e19df`. That set contains no video, so this pair alone does not prove removal of video content.
- Production No Video download for the UI-selected set 2298154 then passed validation at 3,396,031 bytes, with zero video files, compared with one video in its Full package. No Video SHA-256: `601ed905f1f51e532f08b543fd6599da388e57b249ddd6bf7ebc55a3b5efca5b`.
- Full archive 10435 was received but rejected because its legacy .osu files have no embedded Set ID. Identity validation remains strict; a successful HTTP response alone is not counted as recovery.
- Saved jobs retain their original IDs when resumed. A regression loads a snapshot containing the removed legacy setting, reuses its original staging directory without another download and preserves conflicting files.

The 27 October provider-validation preview was `publish/recovery-preview-20261027-mino`. Earlier preview folders and the diagnosis below are historical evidence and do not describe the current provider.

## Results

| Check | Result | Evidence and scope |
| --- | --- | --- |
| Windows Release tests | PASS | 101 automated tests, including official legacy-checksum validation, truncated-entry retry, game-file filtering, generated desktop Start/Cancel/Resume commands, Mino routes and legacy-job resume. |
| Windows portable build/startup | PASS, tested layouts | Published workspace startup/discovery inspected; the production view was also checked with isolated data at 1100 × 720. Filter clipping was fixed and reinspected. Other display scaling, every control/output-mode combination and forced crashes remain outside this check. |
| Native Windows recovery UI | PASS, tested path | Selected a synthetic Songs source, scanned two maps, wrote two Full packages and JSON/CSV/text/hash reports. A second run preserved conflicting files and reported two failures. After closing/reopening the app and moving the synthetic conflicts aside, Resume restored settings and saved both staged packages with the mirror disabled. Source hashes were unchanged. This does not cover every control or output mode. |
| Recovery without a database | PASS | Production scanner and queue recovered two synthetic Songs folders with no osu!.db. Each map had audio, three notes and no published Set ID. Two valid Full packages were produced. Source file SHA-256 values were unchanged. |
| Real osu!lazer import | PASS | Both packages were imported by a copied installation using a separate data directory. Its runtime log records both import titles and selection of Recovery Play Test. The second package used the production handoff adapter. |
| Gameplay | PASS, user confirmed | The user confirmed Recovery Play Test could be played. This covers the small synthetic osu!standard map, not all modes or optional assets. |
| No Video rejection | PASS, automated | A provider response containing a video is rejected; staged and reused output packages receive the same variant check. Actual provider video removal remains unverified. |
| Interrupted download and cancellation | PASS, tested scope | Live Mino transfer cancelled mid-body through the production view-model; fresh processes reused completed output, preserved a conflict and then finished with zero HTTP requests using validated staging. A generated-command regression checks the same lifecycle with a paused HTTP stream. No forced crash, live network outage or byte-range resume was demonstrated. |
| Live Full and No Video downloads | PASS, tested sets | Mino accepted both variants for 1011011; Full and No Video for 2298154 passed. Legacy 1785 and 47887 now pass official-checksum verification. Set 10435 failed the older rule and has not been rechecked with this fallback. |
| Real Stable client import/gameplay | PARTIAL | A newly installed Stable client was copied with binaries only and fresh settings into a separate test folder. Production handoff copied Recovery Play Test with identical SHA-256; the client extracted its .osu and audio files. A Windows permission prompt interrupted the test; the user reported the game could not continue. Gameplay is unverified. Original Stable database/config hashes were unchanged. |
| Synthetic scanner scale | PASS, limited scope | Production scanner found 10,000 sets in 2,804 ms. Harness peak working set was 75,841,536 bytes (about 72 MiB), including fixture creation. Each set used placeholder audio; this is a metadata/IO benchmark, not a playable library or a cold-cache guarantee. |
| Synthetic UI scale | PASS, limited scope | Native UI displayed 10,000 candidates; filtering found one matching row. After deferred cover loading, the process remained responsive with 291,655,680 bytes working set (about 278 MiB), versus about 1,199 MiB observed before the change. This is a single-machine smoke measurement, not a fixed memory limit or a full latency benchmark. |
| Linux, all UI modes, large real library, actual disk full | NOT CHECKED | CI is configured but has not been run on GitHub in this session. Blocked-write recovery is tested; a real disk was not filled. |

## Import evidence and source boundaries

Private fixtures and logs are retained locally under `.recovery/validation-artifacts-20261026`, `.recovery/lazer-validation-20261026`, `.recovery/stable-validation-20261026` and `.recovery/ui-validation-20261026`; these directories are ignored by Git. Copied osu! binaries are test tools and are not included in the recovery preview.

The isolated client log records:

- `Imported Synthetic validation - Recovery Bootstrap (OsuLibraryRecovery)!`
- `Imported Synthetic validation - Recovery Play Test (OsuLibraryRecovery)!`
- Selection of Recovery Play Test, difficulty Local Smoke Test.

Synthetic package hashes:

| Package | SHA-256 |
| --- | --- |
| Recovery Bootstrap | `20a855856a14cdb7780ad7e2ea6746e5b9b6d727c686a1f13568e7e68abf1343` |
| Recovery Play Test | `5cf90b82cce9a22f275c9b0ebece4d366aff9cba4cfbed7d52589e3bf8a0052b` |

The copied installation has its own framework.ini and storage.ini. Portable storage behavior was checked against primary source and the installed osu.Framework assembly (version 2026.921.1.0). Imports were observed in the copied client's data logs. The original live library's metadata changed, and its own client runtime log also showed activity during validation, so its before/after immutability check is inconclusive. No claim of an unchanged live database is made. The synthetic recovery source's content hashes were verified unchanged.

Production status remains SubmittedToClient after handoff. This manual test does not add an automatic import-verification mechanism to the application.

## UI correction and scale finding

The local scan now updates the main status with its result, replacing the account-discovery prompt. A blocked destination test confirms that the workspace becomes editable again, preserves existing data and resumes from a fresh view model after the obstacle is removed.

The first 10,000-row UI run remained responsive and filtering returned one matching row, but process working set reached about 1,199 MiB. Each row constructor started a cover request, including offscreen rows. A networking-event regression reproduced this unwanted request before the fix. Cover loading now starts when the virtualized row binds its image. The new regression and full suite pass. A fresh build with the same synthetic source displayed all 10,000 candidates and filtered to one row at about 278 MiB working set. A process check asserted responsiveness and working set below 500 MiB for that smoke run; this threshold is not an application guarantee.

## Remaining work

1. Verify gameplay/import for downloaded packages, continue provider coverage, and investigate safe identity checks for legacy maps without embedded Set IDs.
2. Resolve the Stable client startup interruption and verify gameplay on its separate test installation.
3. Cover remaining UI modes, actual disk-full behavior and a large real test library; run Windows/Linux CI and Linux desktop checks.
4. Keep Realm asset reconstruction as a separate investigation. This preview does not undelete disk sectors or reconstruct the original Realm database.

## Download failure diagnosis — 26 October 2026

Historical diagnosis of the provider removed on 27 October. Direct HTTP checks outside the application isolated these failures to responses from Nerinyan's services:

| Request/check | Observed result |
| --- | --- |
| api.nerinyan.moe/d/1011011 | HTTP 302 to https://dl.nerinyan.moe/v2/d/1011011 |
| Redirect target, Full | HTTP 404, JSON error not_found, message Beatmapset not found or download failed |
| No Video, using the website's noVideo=1 query | Same 404 and JSON error, also with a browser User-Agent and website Referer through curl |
| No Video, nv=1 alias | Same 404 and JSON error |
| api.nerinyan.moe/health and /status | HTTP 530 with body error code: 1033 |
| Official osu! page for set 1011011 | Title new beginnings, availability.download_disabled=false |
| Nerinyan website's current main.408f6d6f.js | Uses api.nerinyan.moe/d/{id} and noVideo=1, consistent with the app's base URL. Public provider code also accepts noVideo as a boolean and nv as an alias. |

[Cloudflare documents error 1033](https://developers.cloudflare.com/tunnel/troubleshooting/) as a tunnel connection failure: Cloudflare cannot find a healthy cloudflared instance to receive traffic. This directly establishes a provider infrastructure problem for the tested health/status routes. The download endpoint separately returns an ambiguous error covering both a missing map and a download failure. A shared backend/upstream outage is plausible, but the exact causal link between the tunnel failure and download 404 cannot be proven without the operator's deployed code and logs.

The observed Full failure occurs before package validation or osu! import. Changing the No Video query or browser-style headers did not restore downloads. No application code, credentials or provider selection was changed during this diagnosis. The local curl error response is retained under `.recovery/download-diagnosis-20261026`.

## Reference checks

- [Mino API documentation](https://catboy.best/docs) and [provider information](https://catboy.best/about) identify the selected download service; live Full and No Video routes were tested separately from account discovery.
- [osu! desktop startup and IPC](https://github.com/ppy/osu/blob/master/osu.Desktop/Program.cs): a second client can submit to an already running instance; close regular clients before an isolated import test.
- [Framework portable storage selection](https://github.com/ppy/osu-framework/blob/master/osu.Framework/Platform/DesktopGameHost.cs): framework.ini selects startup-directory storage.
- [Nerinyan download query handling](https://github.com/Nerinyan/nerinyan-download-apiv1/blob/main/route/download/downloadBeatmapSetV2.go): supports the noVideo query used by the downloader.
- Official pages for [set 10435](https://osu.ppy.sh/beatmapsets/10435) and [set 39804](https://osu.ppy.sh/beatmapsets/39804) were available during verification; the mirror still returned 404.
