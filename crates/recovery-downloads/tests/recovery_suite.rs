use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use md5::{Digest, Md5};
use recovery_core::{
    apply_filter, apply_sort, deduplicate, BeatmapDifficulty, BeatmapMetadata, BeatmapSet,
    BeatmapSortMode, DownloadVariant, EvidenceLevel, EvidenceRecord, FilterCriteria,
    LibraryFilterMode, LocalFileState, OutputMode, RecoveryItemStatus, RecoveryPaths, Ruleset,
    TargetClient,
};
use recovery_downloads::{
    format_speed, ArchiveValidator, BeatmapDownloadProvider, BeatmapDownloader,
    CustomUrlDownloadProvider, LocalPackageBuilder, MinoDownloadProvider, RecoveryJob,
    RecoveryJobStore, RecoveryQueueManager, MISMATCHED_SET_ID_MESSAGE, MISSING_SET_ID_MESSAGE,
};
use recovery_import::{
    verify_submitted_sets, ClientImportHandoff, LazerImportHandoff, LazerInstallation,
    StableImportHandoff, StableInstallation, StablePathDetector,
};
use recovery_local::{
    scan_installed_library, scan_logs, scan_manifest_json, scan_replays, scan_stable_library,
};
use recovery_packaging::{ManifestGenerator, ZipBundleGenerator};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

struct TempDir(PathBuf);
impl TempDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sample_osu(set_id: i32, audio: &str) -> String {
    format!(
        "osu file format v14\n[General]\nAudioFilename:{audio}\nMode:3\n[Metadata]\nTitle:Test Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\nBeatmapID:123\nBeatmapSetID:{set_id}\n"
    )
}

fn write_osz(path: &Path, set_id: i32, audio_byte: u8, with_video: bool) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    let f = File::create(path).unwrap();
    let mut zip = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("map.osu", opts).unwrap();
    zip.write_all(sample_osu(set_id, "audio.mp3").as_bytes()).unwrap();
    zip.start_file("audio.mp3", opts).unwrap();
    zip.write_all(&[audio_byte, 2, 3]).unwrap();
    if with_video {
        zip.start_file("background.mp4", opts).unwrap();
        zip.write_all(&[9, 8, 7, 6]).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn metadata_parse_and_deduplication_merge_plays_and_preserve_selection() {
    let meta = BeatmapMetadata::parse(&sample_osu(100, "audio.mp3")).unwrap();
    assert_eq!(meta.set_id, 100);
    assert_eq!(meta.audio_filename, "audio.mp3");
    assert_eq!(meta.ruleset_id, 3);

    let mut s1 = BeatmapSet {
        set_id: 100,
        title: "Discovered Set 100".to_string(),
        is_selected: false,
        evidence: vec![EvidenceRecord {
            level: EvidenceLevel::ProbableLocal,
            source_type: "log".to_string(),
            source_reference: "runtime.log".to_string(),
            play_count: None,
            discovered_at: Utc::now(),
        }],
        ..Default::default()
    };
    let mut s2 = BeatmapSet {
        set_id: 100,
        artist: "xi".to_string(),
        title: "FREEDOM DiVE".to_string(),
        mapper: "Nakagawa-Kanon".to_string(),
        status: "ranked".to_string(),
        difficulties: vec![BeatmapDifficulty {
            beatmap_id: 1001,
            version: "FOUR DIMENSIONS".to_string(),
            star_rating: 7.5,
            ruleset_id: 0,
        }],
        evidence: vec![EvidenceRecord {
            level: EvidenceLevel::ConfirmedOnline,
            source_type: "API".to_string(),
            source_reference: "BeatmapId:1001".to_string(),
            play_count: Some(50),
            discovered_at: Utc::now(),
        }],
        ..Default::default()
    };
    s1.requested_variant_override = Some(DownloadVariant::NoVideo);
    s2.has_game_files = true;

    let merged = deduplicate(vec![s1, s2]);
    assert_eq!(merged.len(), 1);
    let m = &merged[0];
    assert_eq!(m.title, "FREEDOM DiVE");
    assert_eq!(m.total_play_count(), 50);
    assert!(!m.is_selected);
    assert!(m.has_game_files);
    assert_eq!(m.resolve_variant(DownloadVariant::Full), DownloadVariant::NoVideo);
}

#[test]
fn filters_and_sorting_separate_presence_packages_and_failures() {
    let sets = vec![
        BeatmapSet { set_id: 1, title: "Gurenge".into(), artist: "LiSA".into(), status: "ranked".into(), has_game_files: true, ..Default::default() },
        BeatmapSet { set_id: 2, title: "Cyaegha".into(), artist: "USAO".into(), status: "loved".into(), recovery_status: RecoveryItemStatus::Completed, sha256_hash: Some("abc".into()), file_size_bytes: Some(10), ..Default::default() },
        BeatmapSet { set_id: 3, title: "Broken".into(), artist: "X".into(), status: "graveyard".into(), recovery_status: RecoveryItemStatus::Failed, ..Default::default() },
    ];

    let in_game = apply_filter(&sets, &FilterCriteria { library_filter: LibraryFilterMode::GameFilesFound, ..Default::default() });
    assert_eq!(in_game.len(), 1);
    assert_eq!(in_game[0].set_id, 1);

    let not_in = apply_filter(&sets, &FilterCriteria { library_filter: LibraryFilterMode::NotInGame, ..Default::default() });
    assert_eq!(not_in.len(), 2);

    let failed = apply_filter(&sets, &FilterCriteria { library_filter: LibraryFilterMode::Failed, ..Default::default() });
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].set_id, 3);

    let sorted = apply_sort(sets, BeatmapSortMode::Title);
    assert_eq!(sorted.iter().map(|s| s.set_id).collect::<Vec<_>>(), vec![3, 2, 1]);
}

#[test]
fn archive_validator_checks_html_empty_crc_video_and_official_legacy_checksums() {
    let tmp = TempDir::new("val");

    let html = tmp.path().join("err.osz");
    std::fs::write(&html, "<!DOCTYPE html><html><head></head></html>").unwrap();
    let res = ArchiveValidator::validate_osz(&html, Some(1), false, None);
    assert!(!res.is_valid);
    assert!(res.error_message.unwrap().contains("HTML"));

    let with_vid = tmp.path().join("vid.osz");
    write_osz(&with_vid, 1, 1, true);
    assert!(ArchiveValidator::validate_osz(&with_vid, Some(1), false, None).is_valid);
    let nv = ArchiveValidator::validate_osz(&with_vid, Some(1), true, None);
    assert!(!nv.is_valid);
    assert!(nv.error_message.unwrap().contains("video"));

    // Legacy ID-less map rejected without official checksum, accepted when every beatmap matches
    let legacy = tmp.path().join("legacy.osz");
    write_osz(&legacy, -1, 1, false);
    let rej = ArchiveValidator::validate_osz(&legacy, Some(1785), false, None);
    assert!(!rej.is_valid);
    assert_eq!(rej.error_message.as_deref(), Some(MISSING_SET_ID_MESSAGE));

    let hash = hex::encode(Md5::digest(sample_osu(-1, "audio.mp3").as_bytes()));
    let mut official = HashSet::new();
    official.insert(hash);
    assert!(ArchiveValidator::validate_osz(&legacy, Some(1785), false, Some(&official)).is_valid);

    // Stale Set ID rejected without official proof, accepted with proof
    let stale = tmp.path().join("stale.osz");
    write_osz(&stale, 60284, 1, false);
    let stale_rej = ArchiveValidator::validate_osz(&stale, Some(18260), false, None);
    assert_eq!(stale_rej.error_message.as_deref(), Some(MISMATCHED_SET_ID_MESSAGE));
    let stale_hash = hex::encode(Md5::digest(sample_osu(60284, "audio.mp3").as_bytes()));
    let mut stale_official = HashSet::new();
    stale_official.insert(stale_hash);
    assert!(ArchiveValidator::validate_osz(&stale, Some(18260), false, Some(&stale_official)).is_valid);
}

#[test]
fn local_no_video_packaging_strips_video_from_folder_and_osz() {
    let tmp = TempDir::new("local_nv");
    let ct = CancellationToken::new();

    let song_dir = tmp.path().join("Songs").join("101 Map");
    std::fs::create_dir_all(&song_dir).unwrap();
    std::fs::write(song_dir.join("map.osu"), sample_osu(101, "audio.mp3")).unwrap();
    std::fs::write(song_dir.join("audio.mp3"), [1, 2, 3]).unwrap();
    std::fs::write(song_dir.join("bg.mp4"), [9, 9, 9]).unwrap();
    std::fs::write(song_dir.join("private.txt"), "do not include").unwrap();

    let set = BeatmapSet {
        set_id: 101,
        local_source_directory: Some(song_dir.to_string_lossy().to_string()),
        local_state: LocalFileState::PackageAvailable,
        ..Default::default()
    };
    let out_folder_osz = tmp.path().join("out").join("101.osz");
    LocalPackageBuilder::build_from_folder(&set, &out_folder_osz, true, &ct).unwrap();
    assert!(ArchiveValidator::validate_osz(&out_folder_osz, Some(101), true, None).is_valid);

    let local_pkg = tmp.path().join("local_pkg").join("202.osz");
    write_osz(&local_pkg, 202, 1, true);
    let out_pkg_osz = tmp.path().join("out").join("202.osz");
    LocalPackageBuilder::build_from_package(&local_pkg, &out_pkg_osz, Some(202), true, &ct).unwrap();
    assert!(ArchiveValidator::validate_osz(&out_pkg_osz, Some(202), true, None).is_valid);
}

#[test]
fn local_scanner_and_artefacts_enforce_evidence_boundaries() {
    let tmp = TempDir::new("scan");
    let ct = CancellationToken::new();

    // Realm reference is ProbableLocal / EvidenceOnly, never installed
    std::fs::write(tmp.path().join("client.realm"), "binary beatmapsets/987654 end").unwrap();
    let lazer = scan_installed_library(tmp.path(), |_| {}, &ct).unwrap();
    assert_eq!(lazer.recovery_candidates.len(), 1);
    assert_eq!(lazer.recovery_candidates[0].set_id, 987654);
    assert_eq!(lazer.recovery_candidates[0].local_state, LocalFileState::EvidenceOnly);
    assert!(!lazer.recovery_candidates[0].is_installed);

    // Stable Songs folder missing audio is LocalFilesFound (not PackageAvailable)
    let missing_audio_dir = tmp.path().join("Songs").join("1 NoAudio");
    std::fs::create_dir_all(&missing_audio_dir).unwrap();
    std::fs::write(missing_audio_dir.join("map.osu"), sample_osu(1, "audio.mp3")).unwrap();
    let stable = scan_stable_library(tmp.path(), |_| {}, &ct).unwrap();
    assert_eq!(stable.recovery_candidates.len(), 1);
    assert_eq!(stable.recovery_candidates[0].local_state, LocalFileState::LocalFilesFound);
    assert!(stable.recovery_candidates[0].local_source_directory.is_none());

    // Manifest round-trip + CSV formula escape
    let set = BeatmapSet {
        set_id: 12,
        artist: "=EVIL()".into(),
        title: "Title".into(),
        mapper: "Mapper".into(),
        status: "ranked".into(),
        difficulties: vec![BeatmapDifficulty { beatmap_id: 55, version: "Insane".into(), star_rating: 5.0, ruleset_id: 0 }],
        ..Default::default()
    };
    let manifest_path = tmp.path().join("manifest.json");
    std::fs::write(&manifest_path, ManifestGenerator::generate_json_manifest(&[set.clone()], "User")).unwrap();
    let restored = scan_manifest_json(&manifest_path).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].set_id, 12);
    assert!(!restored[0].is_installed);

    let csv = ManifestGenerator::generate_csv_manifest(&[set]);
    assert!(csv.contains("\"'=EVIL()\""));

    // Log scanner & replay scanner
    let log_file = tmp.path().join("runtime.log");
    std::fs::write(&log_file, "Fetching https://osu.ppy.sh/beatmapsets/555555\n").unwrap();
    let log_sets = scan_logs(&log_file, |_| {}, &ct).unwrap();
    assert_eq!(log_sets.len(), 1);
    assert_eq!(log_sets[0].set_id, 555555);

    let replay_file = tmp.path().join("play.osr");
    let mut rep_bytes = vec![0u8, 1, 2, 3, 4, 0x0b, 32];
    rep_bytes.extend_from_slice("a".repeat(32).as_bytes());
    rep_bytes.push(0x0b);
    rep_bytes.push(6);
    rep_bytes.extend_from_slice(b"Player");
    std::fs::write(&replay_file, rep_bytes).unwrap();
    let replays = scan_replays(&replay_file, &ct).unwrap();
    assert_eq!(replays.len(), 1);
    assert_eq!(replays[0].md5_hash.as_deref(), Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
}

#[test]
fn providers_speed_formatting_and_zip_bundle_work() {
    assert!(CustomUrlDownloadProvider::new("http://insecure/d/{id}", None, None).is_err());
    assert!(CustomUrlDownloadProvider::new("https://mirror.example/d/no-id", None, None).is_err());
    let custom = CustomUrlDownloadProvider::new("https://mirror.example/d/{id}", Some("https://mirror.example/d/{id}n"), Some("My Mirror")).unwrap();
    assert_eq!(custom.display_name(), "My Mirror");
    assert_eq!(custom.build_download_url(42, DownloadVariant::NoVideo).unwrap().as_str(), "https://mirror.example/d/42n");
    assert_eq!(MinoDownloadProvider.build_download_url(42, DownloadVariant::Full).unwrap().as_str(), "https://catboy.best/d/42");
    assert_eq!(format_speed(0.0), "0 KB/s");
    assert_eq!(format_speed(512.0 * 1024.0), "512 KB/s");
    assert_eq!(format_speed(1.5 * 1024.0 * 1024.0), "1.50 MB/s");

    let tmp = TempDir::new("bundle");
    let osz = tmp.path().join("pkg.osz");
    write_osz(&osz, 1234, 1, false);
    let set = BeatmapSet {
        set_id: 1234,
        artist: "Camellia".into(),
        title: "GHOST".into(),
        sha256_hash: Some("deadbeef".into()),
        recovery_status: RecoveryItemStatus::Completed,
        ..Default::default()
    };
    let zip_path = tmp.path().join("bundle.zip");
    ZipBundleGenerator::build_bundle(&zip_path, "User", &[(set.clone(), osz)], &[set]).unwrap();
    let archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
    let names: Vec<String> = (0..archive.len()).map(|i| archive.name_for_index(i).unwrap().to_string()).collect();
    assert!(names.contains(&"manifest.json".to_string()));
    assert!(names.contains(&"manifest.csv".to_string()));
    assert!(names.contains(&"checksums.sha256".to_string()));
    assert!(names.contains(&"recovery-report.txt".to_string()));
    assert!(names.contains(&"beatmaps/1234 Camellia - GHOST.osz".to_string()));
}

#[test]
fn stable_conflict_handoff_lazer_safety_and_import_verification() {
    let tmp = TempDir::new("handoff");
    let ct = CancellationToken::new();

    // Lazer safety check
    let lazer_dir = tmp.path().join("lazer_data");
    let lazer_handoff = LazerImportHandoff::new(LazerInstallation {
        executable_path: None,
        data_directory: Some(lazer_dir.clone()),
        is_installed: false,
    });
    assert!(!lazer_handoff.is_path_safe_from_live_store(&lazer_dir.join("files").join("ab")));
    assert!(lazer_handoff.is_path_safe_from_live_store(&tmp.path().join("staging").join("1.osz")));

    // Stable handoff: idempotent identical file, preserves conflicting file
    let songs = tmp.path().join("Stable").join("Songs");
    std::fs::create_dir_all(&songs).unwrap();
    let staged = tmp.path().join("staging").join("500 Artist - Song.osz");
    write_osz(&staged, 500, 1, false);

    let stable_handoff = StableImportHandoff::new(StableInstallation {
        executable_path: None,
        songs_directory: Some(songs.clone()),
        is_installed: true,
    });
    assert!(stable_handoff.handoff_osz(&staged).success);
    assert!(stable_handoff.handoff_osz(&staged).success);
    let target = songs.join("500 Artist - Song.osz");
    std::fs::write(&target, "Different contents").unwrap();
    let conflict = stable_handoff.handoff_osz(&staged);
    assert!(!conflict.success);
    assert!(conflict.message.contains("preserved"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "Different contents");

    // Stable PathDetector rejects explicit nonexistent path
    assert!(!StablePathDetector::detect(Some(&tmp.path().join("missing"))).is_installed);

    // ImportVerificationService (Stable + Lazer)
    let extracted = songs.join("700 Extracted");
    std::fs::create_dir_all(&extracted).unwrap();
    std::fs::write(extracted.join("map.osu"), sample_osu(700, "audio.mp3")).unwrap();
    std::fs::write(extracted.join("audio.mp3"), [1, 2]).unwrap();
    let mut stable_sets = vec![
        BeatmapSet { set_id: 700, title: "Test Song".into(), artist: "Artist".into(), recovery_status: RecoveryItemStatus::SubmittedToClient, ..Default::default() },
        BeatmapSet { set_id: 701, title: "Missing".into(), artist: "Artist".into(), recovery_status: RecoveryItemStatus::SubmittedToClient, ..Default::default() },
    ];
    let stable_summary = verify_submitted_sets(&mut stable_sets, TargetClient::Stable, Some(&tmp.path().join("Stable")), &ct).unwrap();
    assert_eq!(stable_summary.verified_count, 1);
    assert_eq!(stable_sets[0].recovery_status, RecoveryItemStatus::ImportVerified);
    assert_eq!(stable_sets[1].recovery_status, RecoveryItemStatus::SubmittedToClient);

    // Lazer requires both hashed .osu in files/ AND Imported log line
    let files_dir = lazer_dir.join("files").join("ab");
    let logs_dir = lazer_dir.join("logs");
    std::fs::create_dir_all(&files_dir).unwrap();
    std::fs::create_dir_all(&logs_dir).unwrap();
    std::fs::write(files_dir.join("abcdef01"), sample_osu(800, "audio.mp3")).unwrap();
    std::fs::write(files_dir.join("abcdef02"), sample_osu(801, "audio.mp3").replace("Test Song", "Unlogged")).unwrap();
    std::fs::write(logs_dir.join("runtime.log"), "2026-12-25 [runtime]: Imported Artist - Test Song (Mapper)!\n").unwrap();
    let mut lazer_sets = vec![
        BeatmapSet { set_id: 800, title: "Test Song".into(), artist: "Artist".into(), recovery_status: RecoveryItemStatus::SubmittedToClient, ..Default::default() },
        BeatmapSet { set_id: 801, title: "Unlogged".into(), artist: "Artist".into(), recovery_status: RecoveryItemStatus::SubmittedToClient, ..Default::default() },
    ];
    let lazer_summary = verify_submitted_sets(&mut lazer_sets, TargetClient::Lazer, Some(&lazer_dir), &ct).unwrap();
    assert_eq!(lazer_summary.verified_count, 1);
    assert_eq!(lazer_sets[0].recovery_status, RecoveryItemStatus::ImportVerified);
    assert_eq!(lazer_sets[1].recovery_status, RecoveryItemStatus::SubmittedToClient);
}

#[tokio::test]
async fn redb_job_store_manifest_only_and_staging_cleanup() {
    let tmp = TempDir::new("redb_jobs");
    let jobs_dir = tmp.path().join("jobs");
    let store = RecoveryJobStore::new(&jobs_dir).unwrap();

    let job_id = "a".repeat(64);
    let set1 = BeatmapSet { set_id: 1, title: "One".into(), recovery_status: RecoveryItemStatus::Pending, ..Default::default() };
    let job = RecoveryJob {
        id: job_id.clone(),
        mode: OutputMode::DownloadFolder,
        destination: tmp.path().join("out").to_string_lossy().to_string(),
        username: "User".into(),
        variant: DownloadVariant::Full,
        client: TargetClient::Lazer,
        source_path: None,
        sets: vec![set1.clone()],
    };
    store.save(&job, false).unwrap();

    let mut updated = set1;
    updated.recovery_status = RecoveryItemStatus::Completed;
    updated.sha256_hash = Some("abcd".into());
    store.save_item(&job_id, &updated).unwrap();

    let loaded = store.load(None).unwrap().unwrap();
    assert_eq!(loaded.id, job_id);
    assert_eq!(loaded.sets[0].recovery_status, RecoveryItemStatus::Completed);
    assert_eq!(loaded.sets[0].sha256_hash.as_deref(), Some("abcd"));

    // Queue manifest-only run + staging cleanup only removes finished jobs
    let out_manifest = tmp.path().join("manifest_out");
    let mgr = RecoveryQueueManager::new(BeatmapDownloader::new().unwrap(), 2, Some(jobs_dir.clone()), None);
    let run = mgr
        .run_recovery(
            vec![BeatmapSet { set_id: 99, title: "Offline".into(), ..Default::default() }],
            OutputMode::ManifestOnly,
            out_manifest.to_string_lossy().to_string(),
            "Offline".into(),
            DownloadVariant::Full,
            TargetClient::Lazer,
            None,
            None,
            None,
            |_| {},
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(out_manifest.join(format!("recovery_{}.json", &run.job_id[..12])).is_file());

    // Create a staging file inside the unfinished job and finished job
    let unfinished_dir = jobs_dir.join(&job_id);
    std::fs::create_dir_all(&unfinished_dir).unwrap();
    std::fs::write(unfinished_dir.join("keep.osz"), [1, 2, 3]).unwrap();

    let cleaned = mgr.cleanup_finished_staging().unwrap();
    assert_eq!(cleaned.removed_jobs, 1);
    assert!(!jobs_dir.join(&run.job_id).exists());
    assert!(unfinished_dir.exists());
    assert!(mgr.get_pending_job().unwrap().is_some());

    // Output inside source is rejected
    let source = tmp.path().join("source_osu");
    std::fs::create_dir_all(&source).unwrap();
    let err = RecoveryPaths::require_outside(&source.join("nested"), &[&source]);
    assert!(err.is_err());
    let _ = Ruleset::from_mode_str("mania");
}
