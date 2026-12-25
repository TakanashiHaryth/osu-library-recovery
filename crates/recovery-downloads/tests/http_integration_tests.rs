use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use md5::{Digest, Md5};
use recovery_core::{BeatmapSet, DownloadVariant, OutputMode, RecoveryItemStatus, TargetClient};
use recovery_downloads::{
    BeatmapDownloadProvider, BeatmapDownloader, QueueProgress, RecoveryQueueManager,
};
use reqwest::Client;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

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

struct LocalHttpProvider {
    id: String,
    name: String,
    base_url: String,
}

impl BeatmapDownloadProvider for LocalHttpProvider {
    fn id(&self) -> &str {
        &self.id
    }
    fn display_name(&self) -> &str {
        &self.name
    }
    fn supports_no_video(&self) -> bool {
        true
    }
    fn supports_byte_range_resume(&self) -> bool {
        true
    }
    fn build_download_url(&self, set_id: i32, variant: DownloadVariant) -> Result<Url, String> {
        let suffix = if variant == DownloadVariant::NoVideo { "n" } else { "" };
        Url::parse(&format!("{}/d/{set_id}{suffix}", self.base_url)).map_err(|e| e.to_string())
    }
}

fn sample_osu(set_id: i32) -> String {
    format!(
        "osu file format v14\n[General]\nAudioFilename:audio.mp3\nMode:3\n[Metadata]\nTitle:HTTP Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\nBeatmapID:123\nBeatmapSetID:{set_id}\n"
    )
}

fn build_osz_bytes(set_id: i32, audio_size: usize) -> Vec<u8> {
    let tmp = TempDir::new("osz_bytes");
    let path = tmp.path().join("pkg.osz");
    let f = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("map.osu", opts).unwrap();
    zip.write_all(sample_osu(set_id).as_bytes()).unwrap();
    zip.start_file("audio.mp3", opts).unwrap();
    let audio = vec![0xABu8; audio_size.max(64)];
    zip.write_all(&audio).unwrap();
    zip.finish().unwrap();
    std::fs::read(&path).unwrap()
}

async fn spawn_server<F, Fut>(handler: F) -> String
where
    F: Fn(String, tokio::net::TcpStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let h = handler.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                h(req, stream).await;
            });
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn downloader_resumes_interrupted_transfer_with_http_byte_range() {
    let bytes = Arc::new(build_osz_bytes(77, 16 * 1024));
    let cut_at = bytes.len() / 2;
    let calls = Arc::new(AtomicUsize::new(0));
    let observed_range = Arc::new(Mutex::new(None::<String>));

    let bytes_c = bytes.clone();
    let calls_c = calls.clone();
    let range_c = observed_range.clone();
    let base = spawn_server(move |req, mut stream| {
        let bytes = bytes_c.clone();
        let calls = calls_c.clone();
        let range_out = range_c.clone();
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            if let Some(range_line) = req
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("range:"))
            {
                *range_out.lock().unwrap() = Some(range_line.to_string());
                let from: usize = range_line
                    .split('=')
                    .nth(1)
                    .and_then(|v| v.split('-').next())
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                let tail = &bytes[from..];
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len() - 1,
                    bytes.len(),
                    tail.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(tail).await;
                let _ = stream.shutdown().await;
            } else {
                // Advertise full Content-Length but cut off connection at cut_at
                let header = format!(
                    "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&bytes[..cut_at]).await;
                let _ = stream.shutdown().await;
            }
        }
    })
    .await;

    let provider = Arc::new(LocalHttpProvider {
        id: "mock".into(),
        name: "Mock Range".into(),
        base_url: base,
    });
    let downloader = BeatmapDownloader::with_providers(Client::new(), vec![provider]);
    let tmp = TempDir::new("http_range");
    let target = tmp.path().join("77.osz");

    let res = downloader
        .download_set(
            &BeatmapSet { set_id: 77, title: "Range Song".into(), ..Default::default() },
            &target,
            DownloadVariant::Full,
            |_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    assert!(res.success, "{:?}", res.error_message);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(observed_range
        .lock()
        .unwrap()
        .as_deref()
        .unwrap_or_default()
        .contains(&format!("bytes={cut_at}-")));
    assert_eq!(std::fs::read(&target).unwrap(), *bytes);
}

#[tokio::test]
async fn downloader_falls_back_from_primary_404_to_secondary_and_retries_429() {
    let bytes = Arc::new(build_osz_bytes(55, 4096));
    let primary_calls = Arc::new(AtomicUsize::new(0));
    let secondary_calls = Arc::new(AtomicUsize::new(0));

    let p_calls = primary_calls.clone();
    let primary_base = spawn_server(move |_req, mut stream| {
        let p_calls = p_calls.clone();
        async move {
            p_calls.fetch_add(1, Ordering::SeqCst);
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found")
                .await;
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let s_calls = secondary_calls.clone();
    let bytes_c = bytes.clone();
    let secondary_base = spawn_server(move |_req, mut stream| {
        let s_calls = s_calls.clone();
        let bytes = bytes_c.clone();
        async move {
            let n = s_calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                let _ = stream
                    .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            } else {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&bytes).await;
            }
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let providers: Vec<Arc<dyn BeatmapDownloadProvider>> = vec![
        Arc::new(LocalHttpProvider { id: "p1".into(), name: "Primary Mirror".into(), base_url: primary_base }),
        Arc::new(LocalHttpProvider { id: "p2".into(), name: "Secondary Mirror".into(), base_url: secondary_base }),
    ];
    let downloader = BeatmapDownloader::with_providers(Client::new(), providers);
    let tmp = TempDir::new("http_fallback");
    let target = tmp.path().join("55.osz");

    let res = downloader
        .download_set(
            &BeatmapSet { set_id: 55, title: "Fallback Song".into(), ..Default::default() },
            &target,
            DownloadVariant::Full,
            |_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    assert!(res.success, "{:?}", res.error_message);
    assert_eq!(res.provider_name.as_deref(), Some("Secondary Mirror"));
    assert_eq!(primary_calls.load(Ordering::SeqCst), 1);
    assert_eq!(secondary_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn downloader_verifies_legacy_idless_archive_against_official_http_checksums() {
    let legacy_bytes = Arc::new(build_osz_bytes(-1, 2048));
    let expected_md5 = hex::encode(Md5::digest(sample_osu(-1).as_bytes()));

    let bytes_c = legacy_bytes.clone();
    let mirror_base = spawn_server(move |_req, mut stream| {
        let bytes = bytes_c.clone();
        async move {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(header.as_bytes()).await;
            let _ = stream.write_all(&bytes).await;
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let md5_c = expected_md5.clone();
    let official_base = spawn_server(move |req, mut stream| {
        let md5 = md5_c.clone();
        async move {
            let body = if req.contains("/beatmapsets/1785") {
                format!(
                    "<html><script id=\"json-beatmapset\">{{\"id\":1785,\"beatmaps\":[{{\"checksum\":\"{md5}\"}}]}}</script></html>"
                )
            } else {
                format!(
                    "<html><script id=\"json-beatmapset\">{{\"id\":9999,\"beatmaps\":[{{\"checksum\":\"{}\"}}]}}</script></html>",
                    "0".repeat(32)
                )
            };
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes()).await;
            let _ = stream.write_all(body.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let provider: Arc<dyn BeatmapDownloadProvider> = Arc::new(LocalHttpProvider {
        id: "m".into(),
        name: "Mock".into(),
        base_url: mirror_base,
    });
    let downloader = BeatmapDownloader::with_providers(Client::new(), vec![provider])
        .with_official_base_url(official_base);

    let tmp = TempDir::new("http_legacy");
    let ok_target = tmp.path().join("1785.osz");
    let ok_res = downloader
        .download_set(
            &BeatmapSet { set_id: 1785, title: "Legacy OK".into(), ..Default::default() },
            &ok_target,
            DownloadVariant::Full,
            |_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(ok_res.success, "{:?}", ok_res.error_message);

    let bad_target = tmp.path().join("9999.osz");
    let bad_res = downloader
        .download_set(
            &BeatmapSet { set_id: 9999, title: "Legacy Bad".into(), ..Default::default() },
            &bad_target,
            DownloadVariant::Full,
            |_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(!bad_res.success);
    assert!(!bad_target.exists());
}

#[tokio::test]
async fn queue_manager_emits_live_byte_progress_and_speed_for_single_map() {
    let bytes = Arc::new(build_osz_bytes(909, 256 * 1024));
    let bytes_c = bytes.clone();
    let base = spawn_server(move |_req, mut stream| {
        let bytes = bytes_c.clone();
        async move {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(header.as_bytes()).await;
            // Stream in 3 spaced chunks so progress throttling emits intermediate updates
            let chunk = bytes.len() / 3;
            let _ = stream.write_all(&bytes[..chunk]).await;
            let _ = stream.flush().await;
            tokio::time::sleep(std::time::Duration::from_millis(180)).await;
            let _ = stream.write_all(&bytes[chunk..chunk * 2]).await;
            let _ = stream.flush().await;
            tokio::time::sleep(std::time::Duration::from_millis(180)).await;
            let _ = stream.write_all(&bytes[chunk * 2..]).await;
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let provider: Arc<dyn BeatmapDownloadProvider> = Arc::new(LocalHttpProvider {
        id: "slow".into(),
        name: "Slow Mirror".into(),
        base_url: base,
    });
    let tmp = TempDir::new("http_live_prog");
    let mgr = RecoveryQueueManager::new(
        BeatmapDownloader::with_providers(Client::new(), vec![provider]),
        1,
        Some(tmp.path().join("jobs")),
        None,
    );
    let updates = Arc::new(Mutex::new(Vec::<QueueProgress>::new()));
    let u_c = updates.clone();
    let out = mgr
        .run_recovery(
            vec![BeatmapSet { set_id: 909, title: "Live Speed Song".into(), artist: "A".into(), ..Default::default() }],
            OutputMode::DownloadFolder,
            tmp.path().join("out").to_string_lossy().to_string(),
            "User".into(),
            DownloadVariant::Full,
            TargetClient::Lazer,
            None,
            None,
            Some(1),
            move |p| u_c.lock().unwrap().push(p),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(out.sets[0].recovery_status, RecoveryItemStatus::Completed);
    let captured = updates.lock().unwrap();
    assert!(captured.iter().any(|p| p.percentage > 0.0
        && p.percentage < 100.0
        && p.bytes_per_second > 0.0
        && p.status_message.contains("Downloading Live Speed Song")));
}
