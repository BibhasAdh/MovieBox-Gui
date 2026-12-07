//! Connects the watch party client to the embedded player and the frontend.

use std::sync::{Arc, PoisonError};

use moviebox_tui::engine::party::{self, Options, PartyPlayer, Snapshot, Status};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::player::Session;
use crate::state::AppState;

#[derive(Default)]
pub struct Party {
    /// Dropping this leaves the room.
    pub leave: Option<oneshot::Sender<()>>,
    pub status: Status,
    /// Reports from a room we have since left are ignored.
    generation: u64,
}

struct Embedded(AppHandle);

impl Embedded {
    fn with<T>(&self, action: impl FnOnce(&Session) -> T) -> Option<T> {
        let state = self.0.state::<AppState>();
        let player = state.player.lock().unwrap_or_else(PoisonError::into_inner);
        player.as_ref().map(action)
    }

    fn control(&self, action: &str, value: Option<f64>) {
        if let Some(Err(err)) = self.with(|session| session.control(action, value)) {
            log::warn!("watch party could not {action}: {err}");
        }
    }
}

impl PartyPlayer for Embedded {
    fn snapshot(&self) -> Option<Snapshot> {
        self.with(Session::snapshot).flatten()
    }

    fn set_paused(&self, paused: bool) {
        self.control(if paused { "pause" } else { "resume" }, None);
    }

    fn seek(&self, position: f64) {
        self.control("seek", Some(position));
    }
}

pub fn join(app: &AppHandle, options: Options) {
    let (leave, left) = oneshot::channel();
    let generation = {
        let state = app.state::<AppState>();
        let mut current = state.party();
        current.generation += 1;
        current.leave = Some(leave);
        current.generation
    };
    let handle = app.clone();
    let report = move |status: Status| {
        let state = handle.state::<AppState>();
        let mut current = state.party();
        if current.generation == generation {
            current.status = status.clone();
            let _ = handle.emit("party", status);
        }
    };
    let player = Arc::new(Embedded(app.clone()));
    tauri::async_runtime::spawn(party::run(options, player, report, left));
}
