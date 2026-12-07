use std::sync::Arc;
use std::time::Duration;

use moviebox_tui::engine::downloads::{DownloadManager, DownloadRequest, DownloadState};
use moviebox_tui::engine::streams::merge_releases;
use moviebox_tui::providers::models::{ProviderKind, Release, SourceMirror};
use moviebox_tui::service::MovieBoxService;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn release(name: &str, quality: &str, episode: Option<usize>) -> Release {
    Release {
        provider: ProviderKind::Dramachi,
        filename: name.into(),
        quality: Some(quality.into()),
        codec: None,
        language: None,
        size_bytes: None,
        season: episode.map(|_| 1),
        episode,
        mirrors: vec![SourceMirror {
            label: name.into(),
            resolver_url: format!("https://example.com/{name}"),
            headers: Vec::new(),
            direct_file: true,
        }],
        resource_id: None,
    }
}

#[test]
fn merge_keeps_requested_episode_without_duplicates_best_first() {
    let merged = merge_releases(
        ProviderKind::Dramachi,
        vec![
            release("low", "480p", Some(2)),
            release("other", "1080p", Some(3)),
            release("high", "1080p", Some(2)),
            release("high", "1080p", Some(2)),
            release("untagged", "720p", None),
        ],
        1,
        2,
    );
    let names: Vec<_> = merged.iter().map(|r| r.filename.as_str()).collect();
    assert_eq!(names, ["high", "untagged", "low"]);
}

#[tokio::test]
async fn download_queue_writes_the_file_and_rejects_non_http() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                    )
                    .await;
            });
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let manager = DownloadManager::new(Arc::new(MovieBoxService::new()), |_| {});
    let mut request = DownloadRequest {
        url: format!("http://{address}/clip.mp4"),
        headers: Vec::new(),
        max_height: None,
        title: "Clip".into(),
        is_series: false,
        season: 0,
        episode: 0,
        subtitle_url: None,
        subtitle_language: None,
        download_dir: Some(dir.path().to_path_buf()),
    };
    let id = manager.enqueue(request.clone()).unwrap();

    let entry = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let entry = manager.list().into_iter().find(|e| e.id == id).unwrap();
            if matches!(
                entry.state,
                DownloadState::Completed | DownloadState::Failed
            ) {
                break entry;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("download finished");

    assert_eq!(entry.state, DownloadState::Completed, "{}", entry.status);
    assert_eq!(std::fs::read(&entry.path).unwrap(), b"hello");
    assert!(entry.path.starts_with(&*dir.path().to_string_lossy()));

    request.url = "file:///etc/passwd".into();
    assert!(manager.enqueue(request).is_err());
}
