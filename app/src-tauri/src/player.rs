//! The embedded player: one mpv instance drawing into the player window.

use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use moviebox_tui::engine::party::{Snapshot, Title};
use moviebox_tui::history::WatchHistoryItem;
use moviebox_tui::providers::models::PlaybackSource;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::mpv::{Event, Mpv};
use crate::state::AppState;

/// Marks a scheduled showing, so the player can follow the shared clock.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Live {
    /// Shared unix time at which the movie started.
    pub start: u64,
    /// Add to the local clock to get the shared time.
    pub skew: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PlayerState {
    pub live: Option<Live>,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub buffered: f64,
    pub paused: bool,
    pub buffering: bool,
    pub ended: bool,
    pub volume: f64,
    pub height: u32,
    pub tracks: serde_json::Value,
    pub error: Option<String>,
}

pub struct Session {
    mpv: Arc<Mpv>,
    /// What a watch party can follow. None for live TV.
    title: Option<Title>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Session {
    pub fn control(&self, action: &str, value: Option<f64>) -> Result<(), String> {
        let number = value.unwrap_or(0.0).to_string();
        let id = || value.map_or("no".to_string(), |v| (v as i64).to_string());
        match action {
            "toggle_pause" => self.mpv.command(&["cycle", "pause"]),
            "pause" => self.mpv.set("pause", "yes"),
            "resume" => self.mpv.set("pause", "no"),
            "seek" => self.mpv.command(&["seek", &number, "absolute"]),
            "seek_by" => self.mpv.command(&["seek", &number, "relative"]),
            "volume" => self.mpv.set("volume", &number),
            "toggle_mute" => self.mpv.command(&["cycle", "mute"]),
            "audio" => self.mpv.set("aid", &id()),
            "subtitle" => self.mpv.set("sid", &id()),
            _ => Err(format!("unknown player action {action}")),
        }
    }

    pub fn snapshot(&self) -> Option<Snapshot> {
        let title = self.title.clone()?;
        let number = |name: &str| self.mpv.get(name).and_then(|v| v.parse::<f64>().ok());
        let flag = |name: &str| self.mpv.get(name).as_deref() == Some("yes");
        let duration = number("duration").filter(|&d| d > 0.0)?;
        let position = number("time-pos");
        Some(Snapshot {
            title,
            position: position.unwrap_or(0.0),
            duration,
            paused: flag("pause"),
            busy: position.is_none()
                || flag("seeking")
                || flag("paused-for-cache")
                || flag("eof-reached"),
        })
    }

    /// Stops playback and waits until progress is saved and mpv is gone.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct Media {
    pub source: PlaybackSource,
    pub title: String,
    pub party: Option<Title>,
    /// None for live TV, which has no resume position.
    pub history: Option<WatchHistoryItem>,
    pub subtitle: Option<PathBuf>,
    pub proxy: Option<(String, Child)>,
    /// Forced start position, for scheduled channels. Beats the history resume.
    pub start_seconds: Option<u64>,
    /// Set for a scheduled showing.
    pub live: Option<Live>,
}

fn window_id(window: &tauri::WebviewWindow) -> Result<i64, String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as i64),
        RawWindowHandle::AppKit(h) => Ok(h.ns_view.as_ptr() as i64),
        RawWindowHandle::Xlib(h) => Ok(h.window as i64),
        _ => Err("Embedded playback is not supported on this window system.".into()),
    }
}

pub fn start(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    mut media: Media,
) -> Result<Session, String> {
    let resume = media.start_seconds.or_else(|| {
        media.history.as_ref().and_then(|item| {
            let state = app.state::<AppState>();
            let history = state.history();
            history
                .get_item(
                    &item.provider,
                    &item.subject_id,
                    item.season,
                    item.episode,
                    Some(&item.title),
                )
                .filter(|existing| existing.is_in_progress())
                .map(|existing| existing.progress_seconds)
        })
    });

    let url = media
        .proxy
        .as_ref()
        .map_or_else(|| media.source.url.clone(), |(url, _)| url.clone());

    let mut options: Vec<(&str, String)> = vec![
        ("wid", window_id(window)?.to_string()),
        ("input-default-bindings", "no".into()),
        ("input-vo-keyboard", "no".into()),
        ("osc", "no".into()),
        ("keep-open", "yes".into()),
        ("force-window", "yes".into()),
    ];
    // Many releases carry several dubs and start on the first one, so ask for English.
    if media.live.is_some() {
        options.push(("alang", "eng,en".into()));
    }
    // Set MOVIEBOX_MPV_LOG to a file path to debug playback problems.
    if let Ok(path) = std::env::var("MOVIEBOX_MPV_LOG") {
        options.push(("log-file", path));
    }
    let mut header_fields = Vec::new();
    for (name, value) in moviebox_tui::player::mpv_stream_options(
        &url,
        &media.source.headers,
        resume,
        media.source.max_height,
    ) {
        match name {
            "http-header-fields" => header_fields.push(value),
            // A command-line only suffix, used by the yt-dlp hook.
            "ytdl-raw-options-append" => {}
            _ => options.push((name, value)),
        }
    }

    let mpv = Arc::new(Mpv::new(&options)?);
    for field in header_fields {
        mpv.command(&["change-list", "http-header-fields", "append", &field])?;
    }
    mpv.command(&["loadfile", &url])?;

    if let Some(item) = &media.history {
        app.state::<AppState>()
            .history()
            .record_start(item, resume.unwrap_or(0));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let party = media.party.clone();
    let thread = {
        let mpv = mpv.clone();
        let stop = stop.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            run(&app, &mpv, &stop, &media);
            if let Some((_, mut child)) = media.proxy.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(path) = media.subtitle.take() {
                let _ = std::fs::remove_file(path);
            }
        })
    };

    Ok(Session {
        mpv,
        title: party,
        stop,
        thread: Some(thread),
    })
}

fn run(app: &AppHandle, mpv: &Mpv, stop: &AtomicBool, media: &Media) {
    let mut subtitle = media.subtitle.as_ref();
    let mut error = None;
    let mut last_saved = Instant::now();
    let mut was_paused = false;
    let mut progress = (0.0, 0.0);

    while !stop.load(Ordering::SeqCst) {
        match mpv.wait_event(0.25) {
            Event::Shutdown => break,
            Event::Failed(message) => {
                log::error!("playback failed: {message}");
                error = Some(format!("Could not play this stream ({message})."));
            }
            Event::None => {}
        }

        let number = |name: &str| mpv.get(name).and_then(|v| v.parse::<f64>().ok());
        let flag = |name: &str| mpv.get(name).as_deref() == Some("yes");
        let state = PlayerState {
            live: media.live,
            title: media.title.clone(),
            position: number("time-pos").unwrap_or(0.0),
            duration: number("duration").unwrap_or(0.0),
            buffered: number("demuxer-cache-time").unwrap_or(0.0),
            paused: flag("pause"),
            buffering: flag("paused-for-cache"),
            ended: flag("eof-reached"),
            volume: number("volume").unwrap_or(100.0),
            height: number("height").unwrap_or(0.0) as u32,
            tracks: mpv
                .get("track-list")
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default(),
            error: error.clone(),
        };

        // sub-add only works once the file is open.
        if state.duration > 0.0
            && let Some(path) = subtitle.take()
            && let Err(err) = mpv.command(&["sub-add", &path.to_string_lossy(), "select"])
        {
            log::warn!("could not load subtitle: {err}");
        }

        if state.position > 0.0 {
            progress = (state.position, state.duration);
        }
        let just_paused = state.paused && !was_paused;
        was_paused = state.paused;
        if just_paused || last_saved.elapsed() >= Duration::from_secs(5) {
            save(app, media, progress);
            last_saved = Instant::now();
        }

        let _ = app.emit_to("player", "player-state", state);
    }
    save(app, media, progress);
}

fn save(app: &AppHandle, media: &Media, (position, duration): (f64, f64)) {
    let Some(item) = &media.history else { return };
    if position < 1.0 {
        return;
    }
    let completed = duration > 0.0 && position >= duration * 0.90;
    let duration = (duration > 0.0).then_some(duration as u64);
    let state = app.state::<AppState>();
    let mut history = state.history();
    // update_progress ignores a lower position, which would lose a seek backwards.
    history.remove(&item.provider, &item.subject_id, item.season, item.episode);
    history.update_progress(item.clone(), position as u64, duration, completed);
}
