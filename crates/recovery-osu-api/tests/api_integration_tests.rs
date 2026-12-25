use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use recovery_osu_api::OsuApiClient;
use reqwest::Client;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

async fn spawn_api_mock<F, Fut>(handler: F) -> String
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
async fn osu_api_authenticates_stops_repeated_pagination_and_looks_up_checksums() {
    let page_calls = Arc::new(AtomicUsize::new(0));
    let p_calls = page_calls.clone();
    let checksum = "a".repeat(32);
    let cs_c = checksum.clone();

    let base = spawn_api_mock(move |req, mut stream| {
        let p_calls = p_calls.clone();
        let cs = cs_c.clone();
        async move {
            let (status, body) = if req.starts_with("POST /oauth/token") {
                ("200 OK", r#"{"access_token":"tok123","expires_in":3600}"#.to_string())
            } else if req.starts_with("GET /api/v2/users/1 ") {
                ("200 OK", r#"{"id":1,"username":"TestUser","avatar_url":"https://a.ppy.sh/1"}"#.to_string())
            } else if req.starts_with("GET /api/v2/users/1/beatmapsets/most_played") {
                p_calls.fetch_add(1, Ordering::SeqCst);
                // Always return the same 100 items to test repeated-page loop protection
                let items: Vec<serde_json::Value> = (1..=100)
                    .map(|i| {
                        serde_json::json!({
                            "beatmap_id": i,
                            "count": 2,
                            "beatmap": { "id": i, "version": "Normal", "mode": "osu", "difficulty_rating": 3.0 },
                            "beatmapset": { "id": i, "title": "Song", "artist": "Art", "creator": "Map", "status": "ranked", "video": false }
                        })
                    })
                    .collect();
                ("200 OK", serde_json::to_string(&items).unwrap())
            } else if req.starts_with(&format!("GET /api/v2/beatmaps/lookup?checksum={cs}")) {
                assert!(req.contains("authorization: Bearer tok123") || req.contains("Authorization: Bearer tok123"));
                (
                    "200 OK",
                    r#"{"id":12,"beatmapset_id":34,"version":"Hard","mode_int":3,"beatmapset":{"title":"Lookup Song","artist":"Art","creator":"Map","status":"ranked"}}"#.to_string(),
                )
            } else {
                ("404 Not Found", "{}".to_string())
            };

            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    })
    .await;

    let api = OsuApiClient::with_client(Client::new(), base);
    let ct = CancellationToken::new();

    // Unauthenticated checksum lookup returns None without calling server
    assert!(api.lookup_beatmap_by_checksum(&checksum, &ct).await.unwrap().is_none());

    assert!(api.authenticate(1, "secret", &ct).await.unwrap());
    assert!(api.is_authenticated().await);

    let disc = api.discover_player_library("1", &[], |_| {}, &ct).await.unwrap();
    assert_eq!(page_calls.load(Ordering::SeqCst), 2);
    assert_eq!(disc.sets.len(), 100);
    assert!(disc.sets.iter().all(|s| s.total_play_count() == 2));
    assert!(disc.notice.contains("repeated page"));

    let resolved = api.lookup_beatmap_by_checksum(&checksum, &ct).await.unwrap().unwrap();
    assert_eq!(resolved.set_id, 34);
    assert_eq!(resolved.title, "Lookup Song");
    assert_eq!(resolved.difficulties[0].ruleset_id, 3);
}
