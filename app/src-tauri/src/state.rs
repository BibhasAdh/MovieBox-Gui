use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use moviebox_tui::engine::downloads::DownloadManager;
use moviebox_tui::favorites::FavoritesManager;
use moviebox_tui::history::HistoryManager;
use moviebox_tui::service::MovieBoxService;

use crate::party::Party;
use crate::player::Session;

pub struct AppState {
    pub service: Arc<MovieBoxService>,
    pub downloads: DownloadManager,
    history: Mutex<HistoryManager>,
    favorites: Mutex<FavoritesManager>,
    /// Held across player start and stop so that only one instance exists.
    pub player: Mutex<Option<Session>>,
    party: Mutex<Party>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(service: Arc<MovieBoxService>, downloads: DownloadManager) -> Self {
        let mut history = HistoryManager::new();
        history.reconcile_pending_playback_states();
        Self {
            service,
            downloads,
            history: Mutex::new(history),
            favorites: Mutex::new(FavoritesManager::new()),
            player: Mutex::new(None),
            party: Mutex::default(),
        }
    }

    pub fn history(&self) -> MutexGuard<'_, HistoryManager> {
        lock(&self.history)
    }

    pub fn favorites(&self) -> MutexGuard<'_, FavoritesManager> {
        lock(&self.favorites)
    }

    pub fn party(&self) -> MutexGuard<'_, Party> {
        lock(&self.party)
    }

    pub fn stop_player(&self) {
        if let Some(session) = lock(&self.player).take() {
            session.stop();
        }
    }
}
