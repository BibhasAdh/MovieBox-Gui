//! Thin wrappers that expose the core library to the web frontend.

use std::collections::HashMap;

use moviebox_tui::config::{self, Config};
use moviebox_tui::engine::party::{self, Title};
use moviebox_tui::engine::{catalog, downloads, playback, streams};
use moviebox_tui::favorites::FavoriteItem;
use moviebox_tui::history::WatchHistoryItem;
use moviebox_tui::live_movies;
use moviebox_tui::models::BrowseMetrics;
use moviebox_tui::providers::addons::models::InstalledAddon;
use moviebox_tui::providers::models::{
    CatalogItem, MediaDetails, PlaybackSource, ProviderKind, Release, ResolutionIntent,
};
use moviebox_tui::providers::tv::{Channel, M3UParser};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::player::{self, Media};
use crate::state::AppState;

type Result<T> = std::result::Result<T, String>;

#[derive(Serialize)]
pub struct ProviderInfo {
    id: ProviderKind,
    label: &'static str,
}

#[tauri::command]
pub fn providers() -> Vec<ProviderInfo> {
    let config = config::load();
    ProviderKind::ENABLED
        .into_iter()
        .filter(|kind| match kind {
            ProviderKind::MovieBox => config.moviebox_enabled,
            ProviderKind::FourKHdHub => config.fourkhdhub_enabled,
            ProviderKind::Dramachi => config.dramachi_enabled,
            ProviderKind::BdixCircleFtp => config.bdix_circleftp_enabled,
            ProviderKind::BdixDhakaFlix => config.bdix_dhakaflix_enabled,
            ProviderKind::Addons | ProviderKind::YouTube => false,
        })
        .chain(config.youtube_enabled.then_some(ProviderKind::YouTube))
        .chain(config.addons_enabled.then_some(ProviderKind::Addons))
        .map(|id| ProviderInfo {
            id,
            label: id.label(),
        })
        .collect()
}

#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    provider: ProviderKind,
    query: String,
    page: usize,
) -> Result<Vec<CatalogItem>> {
    catalog::search(&state.service, provider, &query, page, false)
        .await
        .map_err(|e| e.user_message(provider))
}

#[tauri::command]
pub async fn suggest(state: State<'_, AppState>, query: String) -> Result<Vec<String>> {
    state.service.suggest(&query).await
}

#[derive(Serialize)]
pub struct Homepage {
    items: Vec<CatalogItem>,
    metrics: HashMap<String, BrowseMetrics>,
}

#[tauri::command]
pub async fn homepage(state: State<'_, AppState>, tab: String, page: usize) -> Result<Homepage> {
    let (items, metrics) = catalog::homepage(&state.service, &tab, page).await?;
    Ok(Homepage { items, metrics })
}

#[tauri::command]
pub async fn details(
    state: State<'_, AppState>,
    provider: ProviderKind,
    id: String,
) -> Result<MediaDetails> {
    catalog::details(&state.service, provider, &id, false)
        .await
        .map_err(|e| e.user_message(provider))
}

#[derive(Serialize)]
pub struct Streams {
    releases: Vec<Release>,
    blocked_addons: Vec<String>,
}

#[tauri::command]
pub async fn episode_streams(
    state: State<'_, AppState>,
    provider: ProviderKind,
    subject_id: String,
    season: usize,
    episode: usize,
    is_series: bool,
    force_refresh: bool,
) -> Result<Streams> {
    let addons = config::load_addons();
    let found = streams::episode_streams(
        &state.service,
        &addons,
        streams::StreamQuery {
            provider,
            subject_id: &subject_id,
            season,
            episode,
            is_series,
            force_refresh,
        },
    )
    .await
    .map_err(|e| e.user_message(provider))?;
    Ok(Streams {
        releases: found.releases,
        blocked_addons: found.blocked_addons,
    })
}

#[derive(Serialize)]
pub struct Prepared {
    source: PlaybackSource,
    subtitles: Vec<moviebox_tui::providers::models::SubtitleOption>,
}

#[tauri::command]
pub async fn prepare_playback(
    state: State<'_, AppState>,
    release: Release,
    siblings: Vec<Release>,
    subject_id: String,
    sibling_ids: Vec<String>,
    season: usize,
    episode: usize,
) -> Result<Prepared> {
    let prepared = playback::prepare(
        &state.service,
        &release,
        &siblings,
        playback::EpisodeRef {
            subject_id: &subject_id,
            sibling_ids: &sibling_ids,
            season,
            episode,
        },
    )
    .await
    .map_err(|e| e.user_message(release.provider))?;
    Ok(Prepared {
        source: prepared.source,
        subtitles: prepared.subtitles,
    })
}

#[derive(Deserialize)]
pub struct PlayRequest {
    source: PlaybackSource,
    title: String,
    subtitle_url: Option<String>,
    /// Absent for live TV.
    details: Option<MediaDetails>,
    season: usize,
    episode: usize,
    stream_filename: Option<String>,
    /// Start this many seconds in, ignoring any saved resume position.
    #[serde(default)]
    start_seconds: Option<u64>,
    /// Set when this is a scheduled showing that follows the shared clock.
    #[serde(default)]
    live: Option<player::Live>,
}

#[tauri::command]
pub async fn play(app: AppHandle, state: State<'_, AppState>, request: PlayRequest) -> Result<()> {
    let source = request.source;
    if !moviebox_tui::net::is_http_url(&source.url) {
        return Err("Only HTTP/HTTPS streams are supported.".into());
    }

    let history = request.details.as_ref().map(|details| {
        let mut item = WatchHistoryItem::from_details(
            source.provider.cache_key(),
            details,
            request.season,
            request.episode,
        );
        item.stream_filename = request.stream_filename.clone();
        item
    });

    let subtitle = match &request.subtitle_url {
        Some(url) => state
            .service
            .download_subtitle_file(url, &source.headers, Some(&request.title))
            .await
            .inspect_err(|err| log::warn!("subtitle download failed: {err}"))
            .ok(),
        None => None,
    };

    let proxy = if playback::needs_proxy(&source) {
        let (url, headers, height) = (
            source.url.clone(),
            source.headers.clone(),
            source.max_height,
        );
        let spawned = tokio::task::spawn_blocking(move || {
            moviebox_tui::proxy::spawn_sidecar(&url, &headers, None, height)
        })
        .await
        .map_err(|e| e.to_string())?;
        spawned
            .inspect_err(|err| log::warn!("stream proxy failed, playing directly: {err}"))
            .ok()
    } else {
        None
    };

    let party = request.details.as_ref().map(|details| Title {
        provider: source.provider.cache_key().to_string(),
        id: details.id.value.clone(),
        season: request.season,
        episode: request.episode,
        title: details.title.clone(),
    });

    state.stop_player();
    let window = match app.get_webview_window("player") {
        Some(window) => window,
        None => WebviewWindowBuilder::new(&app, "player", WebviewUrl::App("index.html".into()))
            .title("MovieBox Player")
            .inner_size(1100.0, 640.0)
            .transparent(true)
            .build()
            .map_err(|e| e.to_string())?,
    };
    let _ = window.set_title(&request.title);
    let _ = window.set_focus();

    let session = player::start(
        &app,
        &window,
        Media {
            source,
            title: request.title,
            party,
            history,
            subtitle,
            proxy,
            start_seconds: request.start_seconds,
            live: request.live,
        },
    )?;
    let previous = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .replace(session);
    if let Some(previous) = previous {
        previous.stop();
    }
    Ok(())
}

#[tauri::command]
pub fn player_control(
    state: State<'_, AppState>,
    action: String,
    value: Option<f64>,
) -> Result<()> {
    let player = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match player.as_ref() {
        Some(session) => session.control(&action, value),
        None => Ok(()),
    }
}

#[derive(Deserialize)]
pub struct DownloadArgs {
    release: Release,
    title: String,
    is_series: bool,
    season: usize,
    episode: usize,
    subtitle_url: Option<String>,
    subtitle_language: Option<String>,
}

#[tauri::command]
pub async fn download_start(state: State<'_, AppState>, args: DownloadArgs) -> Result<u64> {
    let release = args.release;
    let source = if release.provider == ProviderKind::FourKHdHub {
        let client = state
            .service
            .fourk_client
            .as_ref()
            .ok_or("4KHDHub provider is unavailable")?;
        client
            .resolve_release(&release, ResolutionIntent::Download)
            .await
            .map_err(|e| e.user_message())?
    } else {
        let mirror = release
            .mirrors
            .first()
            .ok_or("No downloadable mirror for this release.")?;
        PlaybackSource {
            provider: release.provider,
            url: mirror.resolver_url.clone(),
            headers: mirror.headers.clone(),
            subtitle: None,
            source_label: mirror.label.clone(),
            max_height: Some(release.resolution_u64()).filter(|&h| h > 0),
        }
    };
    state.downloads.enqueue(downloads::DownloadRequest {
        url: source.url,
        headers: source.headers,
        max_height: source.max_height,
        title: args.title,
        is_series: args.is_series,
        season: args.season,
        episode: args.episode,
        subtitle_url: args.subtitle_url,
        subtitle_language: args.subtitle_language,
        download_dir: config::load().download_dir.map(Into::into),
    })
}

#[tauri::command]
pub fn downloads_list(state: State<'_, AppState>) -> Vec<downloads::DownloadEntry> {
    state.downloads.list()
}

#[tauri::command]
pub async fn download_control(state: State<'_, AppState>, id: u64, action: String) -> Result<()> {
    match action.as_str() {
        "pause" => state.downloads.pause(id),
        "resume" => state.downloads.resume(id),
        "remove" => state.downloads.remove(id),
        _ => return Err(format!("unknown download action {action}")),
    }
    Ok(())
}

#[tauri::command]
pub fn history_list(state: State<'_, AppState>) -> Vec<WatchHistoryItem> {
    state.history().recent.iter().rev().cloned().collect()
}

#[tauri::command]
pub fn history_remove(state: State<'_, AppState>, item: WatchHistoryItem) {
    let mut history = state.history();
    history.remove(&item.provider, &item.subject_id, item.season, item.episode);
    history.save();
}

#[tauri::command]
pub fn favorites_list(state: State<'_, AppState>) -> Vec<FavoriteItem> {
    state.favorites().items.clone()
}

/// Returns whether the title is a favorite afterwards.
#[tauri::command]
pub fn favorite_toggle(
    state: State<'_, AppState>,
    provider: ProviderKind,
    details: MediaDetails,
) -> bool {
    let item = FavoriteItem::from_details(provider.cache_key(), &details);
    state.favorites().toggle(item)
}

#[tauri::command]
pub fn config_get() -> Config {
    config::load()
}

#[tauri::command]
pub fn config_set(config: Config) {
    config::save(&config);
}

#[tauri::command]
pub fn addons_list() -> Vec<InstalledAddon> {
    config::load_addons()
}

#[tauri::command]
pub async fn addon_install(state: State<'_, AppState>, url: String) -> Result<Vec<InstalledAddon>> {
    let url = url.trim().to_string();
    let manifest = state.service.addon_client.fetch_manifest(&url).await?;
    let installed = InstalledAddon::from_manifest(url, &manifest);
    let mut addons = config::load_addons();
    addons.retain(|a| a.manifest_url != installed.manifest_url);
    addons.push(installed);
    config::save_addons(&addons);
    let mut settings = config::load();
    if !settings.addons_enabled {
        settings.addons_enabled = true;
        config::save(&settings);
    }
    Ok(addons)
}

/// Toggles or removes an addon. The core metadata addon cannot be changed.
#[tauri::command]
pub fn addon_update(url: String, remove: bool) -> Vec<InstalledAddon> {
    let mut addons = config::load_addons();
    if let Some(index) = addons
        .iter()
        .position(|a| a.manifest_url == url && !a.is_core())
    {
        if remove {
            addons.remove(index);
        } else {
            addons[index].enabled = !addons[index].enabled;
        }
        config::save_addons(&addons);
    }
    addons
}

#[tauri::command]
pub fn tv_playlists_get() -> Vec<String> {
    config::tv_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn tv_playlists_set(playlists: Vec<String>) -> Result<()> {
    let path = config::tv_path().ok_or("No configuration directory.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&playlists).map_err(|e| e.to_string())?;
    moviebox_tui::cache::atomic_write_file(&path, json.as_bytes()).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Channels {
    channels: Vec<Channel>,
    failed: usize,
}

#[tauri::command]
pub async fn tv_channels() -> Channels {
    let playlists = tv_playlists_get();
    let parser = M3UParser::new();
    let results =
        futures::future::join_all(playlists.iter().map(|source| parser.fetch_playlist(source)))
            .await;
    let mut channels = Vec::new();
    let mut failed = 0;
    for result in results {
        match result {
            Ok(found) => channels.extend(found),
            Err(err) => {
                failed += 1;
                log::warn!("tv playlist failed: {err}");
            }
        }
    }
    Channels { channels, failed }
}

#[tauri::command]
pub async fn party_join(app: AppHandle, server: String, room: String, name: String) -> Result<()> {
    let trimmed = |value: String, what: &str| {
        let value = value.trim().to_string();
        if value.is_empty() {
            Err(format!("Enter a {what}."))
        } else {
            Ok(value)
        }
    };
    let options = party::Options {
        server: trimmed(server, "server")?,
        room: trimmed(room, "room code")?,
        name: trimmed(name, "name")?,
    };
    crate::party::join(&app, options);
    Ok(())
}

#[tauri::command]
pub fn party_leave(state: State<'_, AppState>) {
    state.party().leave = None;
}

#[tauri::command]
pub fn party_status(state: State<'_, AppState>) -> party::Status {
    state.party().status.clone()
}

// Live movies: a shared schedule that everyone follows on the wall clock.

/// How long a downloaded pool is trusted before it is fetched again.
const LIVE_POOL_FRESH: std::time::Duration = std::time::Duration::from_secs(600);
/// A pool served from the offline copy is retried sooner.
const LIVE_POOL_FRESH_OFFLINE: std::time::Duration = std::time::Duration::from_secs(60);

const LIVE_MIN_REMAINING_SECS: u64 = 60;
/// How many of the best releases of one source to try before moving on.
const LIVE_RELEASE_ATTEMPTS: usize = 3;

static LIVE_POOL: std::sync::Mutex<Option<(std::time::Instant, live_movies::LoadedPool)>> =
    std::sync::Mutex::new(None);

async fn live_pool() -> Result<live_movies::LoadedPool> {
    {
        let cached = LIVE_POOL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((fetched_at, loaded)) = cached.as_ref() {
            let fresh = if loaded.from_cache {
                LIVE_POOL_FRESH_OFFLINE
            } else {
                LIVE_POOL_FRESH
            };
            if fetched_at.elapsed() < fresh {
                return Ok(loaded.clone());
            }
        }
    }
    let loaded = live_movies::load_pool().await?;
    *LIVE_POOL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some((std::time::Instant::now(), loaded.clone()));
    Ok(loaded)
}

#[derive(Serialize)]
pub struct LiveSchedule {
    /// Corrected unix time at the moment of the call.
    now: u64,
    /// Add this to the local clock to get the shared time.
    skew_secs: i64,
    /// True when the schedule came from the offline copy.
    from_cache: bool,
    slots: Vec<live_movies::Slot>,
}

#[tauri::command]
pub async fn live_movies_schedule(count: usize) -> Result<LiveSchedule> {
    let loaded = live_pool().await?;
    let now = live_movies::corrected(live_movies::local_unix_now(), loaded.skew_secs);
    Ok(LiveSchedule {
        now,
        skew_secs: loaded.skew_secs,
        from_cache: loaded.from_cache,
        slots: loaded.pool.upcoming(now, count.clamp(1, 20)),
    })
}

#[derive(Serialize)]
pub struct LiveStream {
    source: PlaybackSource,
    slot: live_movies::Slot,
    skew_secs: i64,
}

/// Resolves a stream for the movie that is on air now (or next, during a gap).
/// The URL is signed per session, so it is resolved here at play time and
/// never stored in the schedule.
#[tauri::command]
pub async fn live_movies_prepare(state: State<'_, AppState>) -> Result<LiveStream> {
    let loaded = live_pool().await?;
    let now = live_movies::corrected(live_movies::local_unix_now(), loaded.skew_secs);
    // Joining a movie with under a minute left is pointless: take the next one.
    let slot = loaded
        .pool
        .upcoming(now, 2)
        .into_iter()
        .find(|slot| slot.end.saturating_sub(now) >= LIVE_MIN_REMAINING_SECS)
        .ok_or("No movies are scheduled right now.")?;
    let movie = &slot.movie;

    // 4KHDHub carries the 1440p/2160p encodes; MovieBox stops at 1080p. Try
    // the better source first and fall back so a dead mirror never blocks playback.
    let mut source = None;
    if let Some(fourk_id) = movie.fourk_id.as_deref()
        && state.service.fourk_client.is_some()
    {
        match live_source(&state.service, ProviderKind::FourKHdHub, fourk_id).await {
            Ok(found) => source = Some(found),
            Err(error) => log::warn!("live movie: 4KHDHub failed for {}: {error}", movie.title),
        }
    }
    let source = match source {
        Some(source) => source,
        None => live_source(&state.service, movie.provider, &movie.id)
            .await
            .map_err(|error| format!("{} ({})", error, movie.title))?,
    };

    Ok(LiveStream {
        source,
        slot,
        skew_secs: loaded.skew_secs,
    })
}

/// Resolves the best release (see [`live_movies::best_release`]) of one title.
async fn live_source(
    service: &moviebox_tui::service::MovieBoxService,
    provider: ProviderKind,
    id: &str,
) -> Result<PlaybackSource> {
    let addons = config::load_addons();
    let found = streams::episode_streams(
        service,
        &addons,
        streams::StreamQuery {
            provider,
            subject_id: id,
            season: 0,
            episode: 0,
            is_series: false,
            force_refresh: false,
        },
    )
    .await
    .map_err(|e| e.user_message(provider))?;
    // Mirrors are flaky, and one release can fail while the next works, so try
    // the best few in order before giving up on this source.
    let sibling_ids = [id.to_string()];
    let mut failure = "No sources found.".to_string();
    for release in live_movies::ranked_releases(&found.releases)
        .into_iter()
        .take(LIVE_RELEASE_ATTEMPTS)
    {
        match playback::prepare(
            service,
            release,
            &found.releases,
            playback::EpisodeRef {
                subject_id: id,
                sibling_ids: &sibling_ids,
                season: 0,
                episode: 0,
            },
        )
        .await
        {
            Ok(prepared) => return Ok(prepared.source),
            Err(error) => {
                log::warn!("live movie: {} failed: {error:?}", release.filename);
                failure = error.user_message(provider);
            }
        }
    }
    Err(failure)
}
