# Roadmap Osu! Library Recovery

Tarikh: 25 Disember 2026  
Status: Ditulis semula sepenuhnya ke **100% Pure Rust (`egui` / `eframe` + `tokio` + `redb`)** v3.0.0 dengan pariti ciri penuh Fasa A–F; semakan fizikal Linux dan Fasa G (Realm backup) kekal sebagai fasa berasingan  
Sasaran: Membina semula library beatmap apabila database terpadam, rosak, atau tidak lagi mengenali fail tempatan.

## Kemajuan pelaksanaan — 25 Disember 2026

| Bahagian | Sudah dilaksanakan (Rust v3.0.0) | Belum disahkan / fasa berasingan |
| --- | --- | --- |
| A: Asas | Workspace Cargo 7-crate (Rust 2024), build & ujian Release (`cargo test --workspace --release`, 0.16s); pemisahan bukti daripada fail; semakan destinasi & pautan filesystem; dokumen `CONTRIBUTING`, `SECURITY`, `CODE_OF_CONDUCT` | Audit fizikal pada mesin Linux sebenar |
| B: Local-first | Calon tempatan tanpa akaun, identiti map tanpa Set ID, semakan audio, pakej **Full & No Video** daripada folder `Songs` dan pakej `.osz` tempatan, penapisan fail lazer pantas | Pemetaan aset hashed lazer daripada backup Realm (Fasa G) |
| C: Bukti | UI `egui` untuk manifest/replay/log/pakej, lookup checksum dengan API credentials, manifest v1 serta format lama, mod manifest sahaja, perlindungan pagination berulang, pembatalan imbasan/discovery | Liputan discovery akaun sebenar merentas setiap versi klien |
| D: Job | Stor transaksi ACID **`redb`** (`jobs.redb` schema v2), sejarah job & pembersihan staging selesai, abstraksi `BeatmapDownloadProvider` (Mino + custom HTTPS mirror fallback), **HTTP byte-range resume**, *stall timeout* 30s, kemajuan MB/% + kelajuan langsung (`KB/s` / `MB/s`), pilihan muat turun serentak (1–6), override variant per-map | Ujian cakera penuh sebenar pada sistem fail fizikal |
| E: Import | Status `SubmittedToClient` & pengesahan *read-only* `ImportVerified` (`verify_submitted_sets`), pra-semakan sasaran sebelum muat turun, semakan SHA-256 konflik dalam `StableImportHandoff`, butang *Retry failed*, *Verify imports*, *Open output* | Pengesahan permainan osu! Stable sebenar pada pemasangan berasingan |
| F: Keluaran | Ujian Release Rust lulus, simpanan tetapan bukan-rahsia (`settings.json`), dialog Browse asli (`rfd`), ikon multi-resolusi terbenam dalam `.exe` (`build.rs`), binari portable `win-x64` (**11.12 MB** / ZIP **5.98 MB**) + `SHA256SUMS.txt`, aliran GitHub Actions Rust untuk ujian + pakej Windows/Linux | Larian CI pertama selepas push ke GitHub & ujian desktop fizikal Linux |
| G: Realm backup | Kekal sebagai fasa penyiasatan berasingan | Reader Realm dan pembinaan semula pemetaan aset belum dilaksanakan |

Semakan di bahagian 2 ialah baseline sebelum pelaksanaan ini. Keputusan ujian semasa dan batasan penggunaan ada dalam [README](README.md). Benchmark 10,000 calon menggunakan data sintetik untuk eksport/import manifest; ia tidak mengukur imbasan cakera atau respons UI pada library sebenar.

Bukti semakan Windows: 101 ujian Release lulus. Aliran UI username menghasilkan 290 calon dan satu pakej terpilih berjaya dipulihkan melalui Mino. Pakej Full set 2298154 mempunyai satu video; No Video set yang sama disahkan tanpa video. Dua map daripada Songs sintetik tanpa database juga telah diimport ke lazer dan permainan disahkan pengguna. Perlindungan konflik dan resume selepas restart turut diuji. Hash sumber sintetik kekal sama. Imbasan 10,000 set sintetik mengambil 2,804 ms dalam harness; ini bukan ukuran library sebenar. Stable mengekstrak pakej ujian, tetapi permainan belum disahkan selepas gangguan permintaan kebenaran Windows. Lihat [laporan beta](BETA-VALIDATION.md).

## 1. Matlamat dan skop

Utamakan pemulihan beatmap yang boleh dimainkan, dengan hasil yang boleh diperiksa dan kerja yang boleh disambung selepas gangguan. Sasaran awal ialah Windows, untuk osu!lazer dan osu! Stable. Linux sudah mempunyai kod sokongan dan perlu melalui ujian platform sebelum dianggap sedia untuk keluaran.

| Keadaan pengguna | Laluan pemulihan | Batasan |
| --- | --- | --- |
| Database hilang tetapi fail Songs Stable masih ada | Imbas `.osu` dan aset, semak kelengkapan, bina pakej di staging dan import melalui klien | Perlu mengesahkan aset yang diperlukan, bukan bergantung pada nama folder |
| `client.realm` hilang tetapi `files/` lazer masih ada | Inventori fail, cari metadata `.osu`, cuba padankan aset melalui salinan database jika tersedia; muat turun semula set yang dikenal pasti jika pemetaan tidak boleh dipulihkan | Hash kandungan sahaja tidak menjamin nama asal atau hubungan setiap aset boleh dibina semula |
| Ada sandaran, log, replay atau manifest | Gabungkan bukti, selesaikan ID/hash melalui lookup yang tersedia, kemudian pulihkan pakej | Bukti rujukan tidak membuktikan pakej lengkap atau sudah terpasang |
| Database dan fail semuanya hilang | Bina senarai calon daripada sejarah akaun yang tersedia dan muat turun/import semula | Senarai asal, map yang tidak pernah dimainkan, dan aktiviti offline mungkin tidak diketahui |
| Fail fizikal sudah dipadam dari cakera | Terima hasil pemulihan daripada backup atau alat pemulihan cakera sebagai input berasingan | Undelete sektor cakera bukan skop aplikasi ini |

Pemulihan scores, collections, settings dan replay sebagai data permainan ditangguhkan. Replay dalam roadmap ini digunakan sebagai bukti mengenal pasti beatmap sahaja. Jangan menjanjikan pemulihan 100% atau pembinaan semula database asal byte demi byte.

## 2. Kedudukan kod sekarang

Ini semakan statik, bukan pengesahan bahawa semua ciri lulus ujian atau berfungsi pada pemasangan sebenar.

| Komponen | Yang sudah ada | Jurang yang perlu ditutup |
| --- | --- | --- |
| Discovery | Lookup pengguna, most-played, recent scores apabila authenticated, deduplikasi dan filter | Ukur liputan, pagination, kegagalan separa dan tingkah laku setiap sumber; jangan label sebagai sejarah penuh |
| Local scan | Pembacaan `.osu` dalam Songs/hashed store, anggaran tarikh, regex URL dalam Realm | `ScanLocalLibraryAsync` hanya menandakan set yang sudah ada dalam senarai discovery; `DiscoveredBeatmaps` belum digabung sebagai calon recovery baharu |
| Status tempatan | `InstalledSetIds` dan `IsInstalled` | Nama folder atau URL yang dijumpai dalam Realm boleh dianggap installed tanpa semakan kandungan dan import |
| Artifak | Pembaca log, hash replay dan manifest JSON | Aliran UI artifak hanya memanggil log; replay dan manifest belum disambung. Import manifest menjangka `requested_sets/set_id`, sedangkan penjana mengeluarkan `Sets/SetId` |
| Download | Streaming, fail sementara, pilihan no-video dan validasi asas | Nerinyan dipasang terus sebagai sumber lalai; perlu pemilihan provider yang jelas, retry muat turun dan pengurusan kegagalan |
| Integriti | Header ZIP, kewujudan entri `.osu`, hash SHA-256 | Belum mengesahkan kandungan setiap entri, metadata set yang diminta atau aset wajib |
| Queue | Concurrency terhad, pembatalan dan status dalam memori | SQLite dependency sudah ada, tetapi tiada implementasi simpan/resume job ditemukan dalam `src` |
| Output | Folder, ZIP, JSON/CSV dan laporan | `ManifestOnly` wujud dalam enum tetapi queue belum mempunyai cabang khusus yang mengelakkan muat turun |
| Import | Handoff lazer dan salinan `.osz` ke Songs Stable | Handoff/salinan berjaya dianggap completed; belum membuktikan klien selesai mengimport. Ringkasan akhir menggunakan bilangan download walaupun import boleh gagal |
| Dokumentasi | PRD, README dan laporan spike terdahulu | Dakwaan readiness, jumlah ujian, release dan provider perlu diselaraskan dengan hasil verifikasi terkini |

Pada semakan asal, hanya runtime `dotnet` tersedia, jadi build dan ujian belum dapat dijalankan. Semasa pelaksanaan, SDK setempat dipasang dan keputusan terkini direkodkan dalam bahagian kemajuan di atas. Perubahan pengguna yang sudah ada dalam working tree dikekalkan.

## 3. Keputusan reka bentuk

1. Semua sumber pemulihan dibaca sahaja. Output, cache dan database aplikasi sendiri diletakkan di luar folder sumber. Tolak destinasi bertindih, termasuk laluan melalui symlink/junction. Pengecualian terkawal ialah handoff import ke klien sasaran.
2. Untuk analisis database sandaran, sediakan salinan konsisten ketika klien ditutup; gunakan reader bersesuaian versi pada salinan kerja. Jangan anggap pembacaan binary sebagai teks ialah parser Realm yang sah.
3. Asingkan tahap bukti daripada keadaan fail. Cadangan keadaan: `EvidenceOnly`, `LocalFilesFound`, `PackageValidated`, `SubmittedToClient`, `ImportVerified`, `Failed`, `Unavailable` dan `Cancelled`.
4. Simpan bukti pada peringkat difficulty dan set: sumber, lokasi rujukan, ID/hash, masa imbasan dan sebab keyakinan. Sokong calon tanpa Set ID menggunakan hash/ID dalaman; jangan hilangkan map tempatan yang belum diterbitkan.
5. Gunakan sumber tempatan lengkap dahulu. Pengguna memilih Mino (catboy.best) untuk download automatik pada 27 Oktober; nama sumber dipaparkan dalam UI. Integrasi mirror sebagai plugin untuk keluaran umum dalam PRD masih memerlukan kerja berasingan. Sediakan manifest dan pautan rasmi apabila download tidak tersedia.
6. Bezakan pakej dimuat turun, disahkan, diserahkan dan import disahkan. Jika import tidak boleh diperhatikan dengan boleh dipercayai, kekalkan status submitted dan simpan pakej untuk semakan pengguna.

## 4. Fasa pelaksanaan

Anggaran ialah hari kerja fokus untuk seorang pembangun yang biasa dengan C#/.NET. Ia bukan tarikh komitmen dan akan diperhalusi selepas fasa pertama.

### Fasa A — Diagnosis dan kontrak pemulihan (2–3 hari, P0)

- Sediakan .NET SDK yang sepadan dan jalankan build serta ujian sedia ada; rekod baseline tanpa menyentuh perubahan pengguna.
- Wujudkan model keadaan baharu serta pemetaan daripada status lama, supaya bukti tidak tersalah dianggap installed.
- Audit laluan baca/tulis, staging, import dan cancellation; pastikan worker yang sudah bermula ditunggu sebelum cleanup atau queue ditamatkan.
- Selaraskan penilaian semasa dengan PRD dan laporan spike terdahulu. Download access dan no-video kekal perlu dibuktikan bagi provider yang hendak dikeluarkan.

Kriteria siap: senario sumber di bahagian 1 dipetakan kepada aliran yang jelas, baseline direkodkan, dan ujian membuktikan rujukan Realm/nama folder sahaja tidak menjadi `ImportVerified`.

### Fasa B — Local-first recovery untuk database hilang (4–6 hari, P0)

Kebergantungan: Fasa A.

- Gabungkan `DiscoveredBeatmaps` ke senarai utama walaupun tiada online discovery atau akaun dimasukkan.
- Semak fail beatmap dan audio wajib; laporkan aset pilihan yang hilang secara berasingan. Nama folder ialah petunjuk sahaja.
- Sokong Songs Stable sebagai sumber pemulihan lengkap, serta `.osz` tempatan yang disahkan sebelum digunakan semula.
- Bagi lazer, rekod `.osu` yang ditemui dalam hashed store sebagai calon; jangan tandakan library berfungsi hanya kerana fail itu ada.
- Paparkan sebab setiap keputusan: boleh dipakej secara tempatan, perlu download, bukti sahaja atau belum dapat ditentukan.

Kriteria siap: fixture Songs dengan database tiada boleh menghasilkan calon dan pakej boleh import tanpa rangkaian; fail audio hilang ditunjukkan sebagai tidak lengkap; map tanpa Set ID tidak dibuang.

### Fasa C — Gabungan bukti dan manifest yang boleh digunakan semula (4–6 hari, P0)

Kebergantungan: Fasa B.

- Sambungkan pemilihan log, replay dan manifest kepada UI.
- Tambah lookup checksum replay kepada metadata apabila API tersedia; hash yang gagal ditemui kekal sebagai bukti unresolved.
- Versikan skema manifest, selaraskan penjana/pembaca dan tambah keserasian dengan format lama yang benar-benar pernah dikeluarkan.
- Sediakan mod Manifest Only sebenar: eksport tanpa download, tanpa melancarkan klien dan tanpa memerlukan provider muat turun.
- Rekod liputan discovery, sumber yang gagal dan sebab operasi berhenti. Lindungi pagination daripada halaman berulang dan deduplikasi bukti berulang.

Kriteria siap: manifest yang dieksport boleh diimport semula dengan identiti set dan bukti terpelihara; replay yang tidak dikenali tidak hilang senyap; manifest-only berfungsi tanpa rangkaian menggunakan input tempatan.

### Fasa D — Download dan job yang boleh disambung (4–7 hari, P0)

Kebergantungan: Fasa C.

- Tambah stor job SQLite milik aplikasi: job, item, bukti, provider, variant, hash, percubaan, hasil import dan lokasi staging. Gunakan transaksi serta migrasi skema.
- Sambung selepas restart dengan mengesahkan semula fail sedia ada; langkau pakej yang masih sah. Sambung pada peringkat item dahulu; byte-range resume boleh dibuat kemudian apabila provider menyokongnya.
- Tambah retry terhad dengan backoff untuk timeout, 429 dan 5xx; hormati `Retry-After`. Bezakan batal, unavailable, auth failure dan kerosakan fail.
- Gantikan provider yang ditetapkan terus dalam kod dengan adapter dan pemilihan sumber yang jelas. Uji sokongan no-video sebenar; laporkan jika variant tidak tersedia.
- Hadkan saiz muat turun dan pengembangan arkib; baca entri untuk mengesan kerosakan, periksa metadata `.osu` serta kesepadanan Set ID apabila ID diketahui. Tolak nama entri berbahaya sebelum extraction.
- Jangan menimpa output sedia ada tanpa dasar konflik yang jelas. Simpan fail sah ketika gagal/batal supaya pengguna boleh menyambung.

Kriteria siap: tutup aplikasi semasa job, buka semula dan sambung tanpa memuat turun semula pakej sah; 429, offline, fail rosak dan cancellation menghasilkan status serta laporan yang tepat.

### Fasa E — Import, laporan dan pengalaman pengguna (4–6 hari, P0)

Kebergantungan: Fasa D.

- Aliran ringkas: pilih masalah → pilih sumber → scan → semak calon → pilih hasil → recover → semak laporan.
- Gunakan staging di luar stor sumber dan serahkan `.osz` melalui adapter klien; jangan menulis terus ke `client.realm` atau hashed store lazer.
- Buat spike pemerhatian hasil import. Jika tiada kaedah yang boleh dipercayai, paparkan `SubmittedToClient` dan sediakan semakan manual, bukannya mendakwa verified.
- Pastikan semua mod menghasilkan laporan yang mengira downloaded, submitted, verified, skipped, unavailable, failed dan cancelled secara berasingan.
- Simpan pakej selepas handoff sehingga hasil import diketahui atau pengguna memilih cleanup; jelaskan penggunaan ruang staging.

Kriteria siap: kegagalan import tidak dikira sebagai pemulihan berjaya; pengguna boleh mencari pakej dan sebab kegagalan; ujian automatik menggunakan adapter palsu, diikuti semakan manual pada pemasangan ujian.

### Fasa F — Ujian keluaran dan beta (3–5 hari, P0)

Kebergantungan: Fasa E.

- Jalankan matriks Windows lazer/Stable: database tiada, sumber separa, library kosong, paths Unicode, portable install, destinasi tersalah pilih, ruang cakera habis dan restart pertengahan job.
- Uji sumber sebelum/selepas operasi untuk mengesahkan tiada perubahan. Gunakan fixture sintetik, bukan database atau sejarah peribadi dalam repositori.
- Uji library 10,000 set sebagai sasaran prestasi awal; ukur masa imbasan, memori, respons UI dan masa cancellation sebelum menetapkan had rasmi.
- Tambah CI build/test, pakej portable, checksum keluaran dan nota batasan yang konsisten. Semak serta redaksi rahsia/path peribadi daripada log.
- Uji Linux secara berasingan untuk paths, permissions dan handoff; tandakan experimental sehingga matriksnya lulus. macOS selepas beta Windows stabil.

Kriteria siap: semua kriteria P0 mempunyai bukti ujian, README menyatakan kemampuan sebenar, dan beta boleh digunakan tanpa mengubah sumber pemulihan.

### Fasa G — Pemulihan lazer daripada backup Realm (5–10 hari penyiasatan awal, P1)

Boleh dinilai selepas Fasa B. Bukan syarat untuk laluan download semula dan beta P0.

- Kaji reader untuk salinan Realm mengikut versi; tangani backup rosak dan versi tidak disokong tanpa mengubah sumber.
- Jika pemetaan nama fail kepada hash boleh dibaca, bina `.osz` dalam staging daripada aset yang disahkan.
- Uji kes tiada backup langsung. Inventori fail dan pembacaan metadata boleh membantu discovery, tetapi pemetaan audio, gambar dan samples mungkin tidak dapat dipastikan.
- Tetapkan keputusan go/no-go berdasarkan fixture yang mewakili versi sasaran. Jika hubungan aset tidak boleh dibuktikan, kekalkan calon untuk download semula dan laporkan batasan.

Kriteria siap penyiasatan: laporan kebolehlaksanaan, senarai versi disokong dan prototaip pada fixture lengkap/tidak lengkap. Anggaran implementasi penuh ditentukan selepas keputusan ini; jangan menganggap penyiasatan sahaja menghasilkan ciri siap.

## 5. Susunan backlog awal

| Urutan | Tugasan | Modul utama | Bukti penerimaan |
| --- | --- | --- | --- |
| 1 | Betulkan beza evidence, local files dan installed | Core, Local, App | URL/nama folder tidak membuktikan installed |
| 2 | Gabungkan calon tempatan tanpa akaun | Local, App | Scan sahaja boleh mengisi senarai recovery |
| 3 | Manifest round-trip dan mod tanpa download | Packaging, Local, Downloads, App | Eksport → import semula; downloader tidak dipanggil |
| 4 | Sambungkan replay dan lookup hash | Local, OsuApi, App | Hash known/unresolved dipaparkan dengan betul |
| 5 | Simpan job dan resume | Core, Downloads | Restart tidak mengulangi pakej sah |
| 6 | Provider, retry dan validasi kandungan | Downloads | Gangguan rangkaian/fail tidak sah dikendalikan |
| 7 | Hasil import dan laporan tepat | Import, Downloads, Packaging | Handoff gagal tidak dilabel recovered |
| 8 | Matriks keluaran dan dokumentasi | Tests, App, docs, CI | Bukti beta Windows; status Linux dinyatakan |

## 6. Anggaran keseluruhan dan tanda kejayaan

- Laluan beta P0, Fasa A–F: sekitar **21–33 hari kerja fokus**, atau **5–7 minggu** dengan ruang untuk integrasi. Masa kerja sambilan boleh mengambil tempoh kalendar lebih panjang.
- Fasa G menambah **5–10 hari penyiasatan**; usaha produk penuh bergantung pada hasilnya.
- Kejayaan diukur melalui bilangan calon daripada setiap sumber, pakej yang disahkan, import yang boleh disahkan, fail sah yang digunakan semula dan item gagal dengan sebab yang boleh diambil tindakan.
- Peratus pemulihan hanya boleh dikira apabila senarai asal diketahui, contohnya fixture atau manifest rujukan. Bagi pengguna yang kehilangan semua rekod, laporkan jumlah ditemukan/dipulihkan tanpa peratus keseluruhan yang direka.

## 7. Rujukan dan perkara yang masih perlu dibuktikan

Semakan sumber rasmi dibuat pada 25 Oktober 2026:

- [osu!lazer: User file storage](https://github.com/ppy/osu/wiki/User-file-storage) menerangkan stor kandungan berasaskan hash dan pemetaan database. Cadangan memisahkan discovery daripada kelengkapan pakej ialah keputusan reka bentuk roadmap ini.
- [osu! API: Get User Beatmaps](https://osu.ppy.sh/docs/#get-user-beatmaps) mendokumenkan `most_played`, pagination dan jenis respons. Ia tidak dianggap inventori semua fail yang pernah dipasang.
- [osu! API: Lookup Beatmap](https://osu.ppy.sh/docs/#lookup-beatmap) menyediakan lookup berdasarkan checksum, filename atau ID; pelaksanaan perlu mengendalikan hasil yang tidak ditemukan.
- [PRD projek](Osu.md) dan [laporan spike terdahulu](docs/phase-0-spike-report.md) memberikan konteks asal. Status siap dalam dokumen lama tidak menggantikan bukti build, ujian provider dan ujian klien semasa.

Masih perlu dibuktikan melalui pelaksanaan: akses provider dan no-video, liputan sejarah akaun sebenar, keserasian backup Realm, pemerhatian import, serta prestasi library besar.
