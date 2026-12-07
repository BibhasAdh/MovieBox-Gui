//! Sequential, resumable download queue reporting through a callback.

mod helpers;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};

pub use helpers::{clean_ytdlp_error, parse_ytdlp_progress};
use helpers::{is_media_already_downloaded, prepare_target_dir, subtitle_language_from_url};

use crate::service::MovieBoxService;

#[derive(Debug, Clone)]
pub struct DownloadRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub max_height: Option<u64>,
    pub title: String,
    pub is_series: bool,
    pub season: usize,
    pub episode: usize,
    pub subtitle_url: Option<String>,
    pub subtitle_language: Option<String>,
    /// The configured download directory, if the user set one.
    pub download_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadEntry {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub state: DownloadState,
    pub percent: f64,
    pub status: String,
}

struct Job {
    request: DownloadRequest,
    entry: DownloadEntry,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    jobs: Vec<Job>,
    queue: VecDeque<u64>,
    working: bool,
}

type Listener = Arc<dyn Fn(DownloadEntry) + Send + Sync>;

#[derive(Clone)]
pub struct DownloadManager {
    service: Arc<MovieBoxService>,
    inner: Arc<Mutex<Inner>>,
    listener: Listener,
}

impl DownloadManager {
    pub fn new(
        service: Arc<MovieBoxService>,
        listener: impl Fn(DownloadEntry) + Send + Sync + 'static,
    ) -> Self {
        Self {
            service,
            inner: Arc::default(),
            listener: Arc::new(listener),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn list(&self) -> Vec<DownloadEntry> {
        self.lock().jobs.iter().map(|j| j.entry.clone()).collect()
    }

    /// Queues a download. Fails if the file is already on disk or already queued.
    pub fn enqueue(&self, request: DownloadRequest) -> Result<u64, String> {
        if !crate::net::is_http_url(&request.url) {
            return Err("Only HTTP/HTTPS downloads are supported.".into());
        }
        let (target_dir, base_name, destination) = target(&request);
        if is_media_already_downloaded(&target_dir, &base_name) {
            return Err(format!("{base_name} already exists on disk."));
        }
        let path = destination.to_string_lossy().into_owned();
        let entry = {
            let mut inner = self.lock();
            if inner.jobs.iter().any(|j| {
                j.entry.path == path
                    && matches!(
                        j.entry.state,
                        DownloadState::Queued | DownloadState::Running
                    )
            }) {
                return Err(format!("{base_name} is already queued."));
            }
            inner.jobs.retain(|j| j.entry.path != path);
            inner.next_id += 1;
            let entry = DownloadEntry {
                id: inner.next_id,
                name: base_name,
                path,
                state: DownloadState::Queued,
                percent: 0.0,
                status: "Queued".into(),
            };
            inner.queue.push_back(entry.id);
            inner.jobs.push(Job {
                request,
                entry: entry.clone(),
                cancel: Arc::default(),
            });
            entry
        };
        let id = entry.id;
        (self.listener)(entry);
        self.start_worker();
        Ok(id)
    }

    /// Stops a queued or running download, keeping its partial file.
    pub fn pause(&self, id: u64) {
        let entry = {
            let mut inner = self.lock();
            inner.queue.retain(|queued| *queued != id);
            let Some(job) = inner.jobs.iter_mut().find(|j| j.entry.id == id) else {
                return;
            };
            job.cancel.store(true, Ordering::SeqCst);
            if job.entry.state != DownloadState::Queued {
                return;
            }
            job.entry.state = DownloadState::Paused;
            job.entry.status = "Paused".into();
            job.entry.clone()
        };
        (self.listener)(entry);
    }

    pub fn resume(&self, id: u64) {
        let entry = {
            let mut inner = self.lock();
            let Some(job) = inner.jobs.iter_mut().find(|j| j.entry.id == id) else {
                return;
            };
            if !matches!(
                job.entry.state,
                DownloadState::Paused | DownloadState::Failed
            ) {
                return;
            }
            job.cancel = Arc::default();
            job.entry.state = DownloadState::Queued;
            job.entry.status = "Queued".into();
            let entry = job.entry.clone();
            inner.queue.push_back(id);
            entry
        };
        (self.listener)(entry);
        self.start_worker();
    }

    pub fn remove(&self, id: u64) {
        self.pause(id);
        self.lock().jobs.retain(|j| j.entry.id != id);
    }

    fn start_worker(&self) {
        {
            let mut inner = self.lock();
            if inner.working {
                return;
            }
            inner.working = true;
        }
        let manager = self.clone();
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut inner = manager.lock();
                    let job = inner.queue.pop_front().and_then(|id| {
                        inner
                            .jobs
                            .iter()
                            .find(|j| j.entry.id == id)
                            .map(|j| (id, j.request.clone(), j.cancel.clone()))
                    });
                    if job.is_none() && inner.queue.is_empty() {
                        inner.working = false;
                        break;
                    }
                    job
                };
                let Some((id, request, cancel)) = next else {
                    continue;
                };
                manager.update(id, DownloadState::Running, None, "Preparing download...");
                let runner = manager.clone();
                // A separate task so that a panic fails one job, not the queue.
                let outcome =
                    tokio::spawn(async move { runner.run(id, request, cancel).await }).await;
                match outcome {
                    Ok(Ok(true)) => {
                        manager.update(id, DownloadState::Completed, Some(100.0), "Completed")
                    }
                    Ok(Ok(false)) => manager.update(id, DownloadState::Paused, None, "Paused"),
                    Ok(Err(message)) => {
                        manager.update(id, DownloadState::Failed, None, &message);
                    }
                    Err(err) => {
                        log::error!("download task panicked: {err}");
                        manager.update(
                            id,
                            DownloadState::Failed,
                            None,
                            "Download task failed unexpectedly",
                        );
                    }
                }
            }
        });
    }

    fn update(&self, id: u64, state: DownloadState, percent: Option<f64>, status: &str) {
        let entry = {
            let mut inner = self.lock();
            let Some(job) = inner.jobs.iter_mut().find(|j| j.entry.id == id) else {
                return;
            };
            job.entry.state = state;
            job.entry.percent = percent.unwrap_or(job.entry.percent);
            job.entry.status = status.to_string();
            job.entry.clone()
        };
        (self.listener)(entry);
    }

    /// Returns `Ok(true)` when the file is complete and `Ok(false)` when paused.
    async fn run(
        &self,
        id: u64,
        request: DownloadRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<bool, String> {
        let base_dir = crate::service::resolve_download_dir(request.download_dir.as_deref());
        let (target_dir, _, destination) = target(&request);
        prepare_target_dir(&base_dir, &target_dir).await?;

        if let Some(url) = &request.subtitle_url
            && let Err(warning) = self.save_subtitle(&request, url, &destination).await
        {
            log::warn!("{warning}");
        }

        if crate::player::is_dash_url(&request.url)
            || crate::providers::youtube::is_youtube_url(&request.url)
        {
            self.run_ytdlp(id, &request, &destination, cancel).await
        } else {
            self.run_http(id, &request, &destination, cancel).await
        }
    }

    async fn save_subtitle(
        &self,
        request: &DownloadRequest,
        url: &str,
        destination: &std::path::Path,
    ) -> Result<(), String> {
        let extension = crate::service::subtitle_extension_from_url(url);
        let code = request
            .subtitle_language
            .as_deref()
            .and_then(crate::providers::moviebox::title::language_to_code)
            .or_else(|| subtitle_language_from_url(url));
        let path = destination.with_extension(match code {
            Some(code) => format!("{code}.{extension}"),
            None => extension.to_string(),
        });

        let mut builder = self.service.http_client.get(url);
        let referer_host = request
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("referer"))
            .and_then(|(_, value)| crate::proxy::extract_host_authority(value));
        let sub_host = crate::proxy::extract_host_authority(url);
        let same_host = sub_host.is_some() && sub_host == referer_host;
        for (name, value) in &request.headers {
            if crate::proxy::should_forward_header(same_host, name) {
                builder = builder.header(name.as_str(), value.as_str());
            }
        }

        let response = tokio::time::timeout(Duration::from_secs(30), builder.send())
            .await
            .map_err(|_| "subtitle download timed out".to_string())?
            .map_err(|_| "subtitle download failed".to_string())?;
        if !response.status().is_success() {
            return Err(format!("subtitle unavailable ({})", response.status()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| "subtitle read interrupted".to_string())?;
        tokio::fs::write(path, bytes)
            .await
            .map_err(|e| format!("subtitle save failed ({})", e.kind()))
    }

    fn http_client(&self, headers: &[(String, String)]) -> reqwest::Client {
        let mut builder = crate::net::http_client_builder_base()
            .connect_timeout(Duration::from_secs(15))
            .tcp_keepalive(Duration::from_secs(30))
            .pool_max_idle_per_host(32)
            .user_agent(self.service.client.user_agent().to_string());
        let mut map = reqwest::header::HeaderMap::new();
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("user-agent") {
                builder = builder.user_agent(value);
            } else if let (Ok(name), Ok(value)) = (
                reqwest::header::HeaderName::from_bytes(name.as_bytes()),
                reqwest::header::HeaderValue::from_str(value),
            ) {
                map.insert(name, value);
            }
        }
        builder.default_headers(map).build().unwrap_or_else(|err| {
            log::warn!("failed to build download client ({err}), using default");
            self.service.http_client.clone()
        })
    }

    async fn run_http(
        &self,
        id: u64,
        request: &DownloadRequest,
        destination: &std::path::Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<bool, String> {
        let client = self.http_client(&request.headers);
        let manager = self.clone();
        let mut last = Instant::now();
        let result = crate::download::download(
            &client,
            &request.url,
            destination,
            cancel,
            move |progress| {
                let total = progress.total.unwrap_or_default();
                if last.elapsed() < Duration::from_millis(250) && progress.downloaded < total {
                    return;
                }
                last = Instant::now();
                let mb = |bytes: f64| bytes / 1024.0 / 1024.0;
                let percent = if total > 0 {
                    progress.downloaded as f64 / total as f64 * 100.0
                } else {
                    0.0
                };
                let mut status = format!("{:.1}", mb(progress.downloaded as f64));
                if total > 0 {
                    status.push_str(&format!("/{:.1}", mb(total as f64)));
                }
                status.push_str(&format!(" MB | {:.1} MB/s", mb(progress.bytes_per_second)));
                manager.update(id, DownloadState::Running, Some(percent), &status);
            },
        )
        .await;
        match result {
            Ok(crate::download::DownloadOutcome::Completed { .. }) => Ok(true),
            Ok(crate::download::DownloadOutcome::Paused { .. }) => Ok(false),
            Err(error) => {
                log::error!(
                    "download of {} failed: {error}",
                    crate::logging::sanitize_url(&request.url)
                );
                Err(error.user_message())
            }
        }
    }

    async fn run_ytdlp(
        &self,
        id: u64,
        request: &DownloadRequest,
        destination: &std::path::Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<bool, String> {
        let ytdlp = crate::player::find_in_path("yt-dlp")
            .ok_or("Missing yt-dlp, which this download needs.")?;
        if crate::player::find_in_path("ffmpeg").is_none() {
            return Err("Install ffmpeg to download this: it joins the video and audio.".into());
        }

        let mut cmd = tokio::process::Command::new(ytdlp);
        for (name, value) in &request.headers {
            let name: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            let value: String = value.chars().filter(|c| !c.is_control()).collect();
            if name.is_empty() || value.is_empty() {
                continue;
            }
            if name.eq_ignore_ascii_case("user-agent") {
                cmd.arg("--user-agent").arg(value);
            } else {
                cmd.arg("--add-header").arg(format!("{name}: {value}"));
            }
        }
        cmd.arg("-f")
            .arg(crate::player::ytdlp_format_selector(request.max_height))
            .args(["--newline", "--part", "--force-overwrites"])
            .args(["--concurrent-fragments", "32"])
            .args(["--fragment-retries", "10"])
            .args(["--retries", "5"])
            .args(["--socket-timeout", "30"])
            // Small chunks suit DASH from MovieBox, but throttle YouTube.
            .args(if crate::providers::youtube::is_youtube_url(&request.url) {
                ["--merge-output-format", "mp4"]
            } else {
                ["--http-chunk-size", "95K"]
            })
            .arg("-o")
            .arg(destination)
            .arg(&request.url);
        #[cfg(target_os = "windows")]
        {
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            cmd.creation_flags(crate::player::CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        }
        cmd.kill_on_drop(true)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("yt-dlp launch failed ({}).", e.kind()))?;

        let stderr = child.stderr.take();
        let last_error = tokio::spawn(async move {
            let mut last = None;
            if let Some(stderr) = stderr {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    log::debug!("yt-dlp stderr: {line}");
                    if !line.trim().is_empty() {
                        last = Some(line);
                    }
                }
            }
            last
        });

        if let Some(stdout) = child.stdout.take() {
            let mut lines = BufReader::new(stdout).lines();
            let mut stream_index = 0usize;
            let mut best = 0.0f64;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    return Ok(false);
                }
                let line = tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(250)) => continue,
                    line = lines.next_line() => line,
                };
                let Ok(Some(line)) = line else { break };
                if line.contains("[download] Destination:") {
                    stream_index += 1;
                } else if let Some((percent, status)) = parse_ytdlp_progress(&line) {
                    let (percent, status) = if stream_index <= 1 {
                        (percent * 0.90, status)
                    } else {
                        (90.0 + percent * 0.08, format!("Audio | {status}"))
                    };
                    best = best.max(percent);
                    self.update(id, DownloadState::Running, Some(best), &status);
                } else if line.contains("[Merger]") || line.contains("[ffmpeg]") {
                    best = best.max(99.0);
                    self.update(
                        id,
                        DownloadState::Running,
                        Some(best),
                        "Merging audio & video...",
                    );
                }
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|e| format!("Failed to wait for yt-dlp: {e}"))?;
        if status.success() {
            Ok(true)
        } else if cancel.load(Ordering::Relaxed) {
            Ok(false)
        } else {
            Err(match last_error.await.ok().flatten() {
                Some(line) => clean_ytdlp_error(&line),
                None => format!("yt-dlp exited ({status})."),
            })
        }
    }
}

/// Directory, base name and full path the request will be written to.
fn target(request: &DownloadRequest) -> (PathBuf, String, PathBuf) {
    let extension = request
        .url
        .split('?')
        .next()
        .and_then(|path| path.rsplit('.').next())
        .map(str::to_ascii_lowercase)
        .filter(|ext| matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "ts"))
        .unwrap_or_else(|| "mp4".into());
    let title = crate::providers::moviebox::clean_moviebox_title(&request.title);
    let (dir, name) = crate::download::resolve_media_target(
        &crate::service::resolve_download_dir(request.download_dir.as_deref()),
        &crate::download::safe_file_stem(title),
        request.is_series,
        request.season,
        request.episode,
    );
    let destination = dir.join(format!("{name}.{extension}"));
    (dir, name, destination)
}
