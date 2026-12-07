#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod mpv;
mod party;
mod player;
mod state;

use std::sync::Arc;

use moviebox_tui::engine::downloads::DownloadManager;
use moviebox_tui::service::MovieBoxService;
use tauri::{Emitter, Manager, WindowEvent};

use crate::state::AppState;

/// `proxy::spawn_sidecar` re-runs this executable with these arguments.
fn run_proxy_if_requested() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(pos) = args.iter().position(|a| a == "--proxy-for-vlc") else {
        return false;
    };
    let arg = |offset: usize| args.get(pos + offset).cloned().unwrap_or_default();
    let headers: Vec<(String, String)> = serde_json::from_str(&arg(2)).unwrap_or_default();
    let subtitle = Some(arg(3)).filter(|s| !s.is_empty());
    let max_height = arg(4).parse().ok().filter(|&h| h > 0);
    tauri::async_runtime::block_on(moviebox_tui::proxy::run_sidecar(
        arg(1),
        headers,
        subtitle,
        max_height,
    ));
    true
}

async fn poster(app: tauri::AppHandle, path: String) -> Option<Vec<u8>> {
    let url = percent_encoding::percent_decode_str(path.trim_start_matches('/'))
        .decode_utf8()
        .ok()?
        .into_owned();
    if !moviebox_tui::net::is_http_url(&url) {
        return None;
    }
    app.state::<AppState>()
        .service
        .fetch_poster_bytes(&url)
        .await
}

fn main() {
    if run_proxy_if_requested() {
        return;
    }
    moviebox_tui::logging::init();
    // The cache cleaner spawns onto the ambient Tokio runtime.
    tauri::async_runtime::block_on(async { moviebox_tui::cache::clean_old_cache_background() });

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("poster", |context, request, responder| {
            let app = context.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn(async move {
                let (status, body) = match poster(app, path).await {
                    Some(bytes) => (200, bytes),
                    None => (404, Vec::new()),
                };
                let response = tauri::http::Response::builder()
                    .status(status)
                    .header("Cache-Control", "max-age=86400")
                    .body(body)
                    .unwrap_or_default();
                responder.respond(response);
            });
        })
        .setup(|app| {
            let service = Arc::new(MovieBoxService::new());
            let handle = app.handle().clone();
            let downloads = DownloadManager::new(service.clone(), move |entry| {
                let _ = handle.emit("download", entry);
            });
            app.manage(AppState::new(service.clone(), downloads));
            tauri::async_runtime::spawn(async move {
                if let Err(err) = service.client.init().await {
                    log::warn!("MovieBox session setup failed: {err}");
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                window.state::<AppState>().stop_player();
                if window.label() == "main" {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::providers,
            commands::search,
            commands::suggest,
            commands::homepage,
            commands::details,
            commands::episode_streams,
            commands::prepare_playback,
            commands::play,
            commands::player_control,
            commands::download_start,
            commands::downloads_list,
            commands::download_control,
            commands::history_list,
            commands::history_remove,
            commands::favorites_list,
            commands::favorite_toggle,
            commands::config_get,
            commands::config_set,
            commands::addons_list,
            commands::addon_install,
            commands::addon_update,
            commands::tv_playlists_get,
            commands::tv_playlists_set,
            commands::tv_channels,
            commands::party_join,
            commands::party_leave,
            commands::party_status,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the application");
}
