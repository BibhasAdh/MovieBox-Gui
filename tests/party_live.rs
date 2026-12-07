//! Two clients in one room on a real Syncplay server.
//! Run with `cargo test --test party_live -- --ignored --nocapture`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moviebox_tui::engine::party::{
    DEFAULT_SERVER, Options, PartyPlayer, Snapshot, Status, Title, run,
};

struct Fake {
    title: Mutex<Option<Title>>,
    clock: Mutex<(f64, Instant, bool)>,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            title: Mutex::new(None),
            clock: Mutex::new((0.0, Instant::now(), false)),
        })
    }

    fn position(&self) -> f64 {
        let (base, at, paused) = *self.clock.lock().unwrap();
        if paused {
            base
        } else {
            base + at.elapsed().as_secs_f64()
        }
    }

    fn paused(&self) -> bool {
        self.clock.lock().unwrap().2
    }

    fn play(&self, title: Title, position: f64) {
        *self.clock.lock().unwrap() = (position, Instant::now(), false);
        *self.title.lock().unwrap() = Some(title);
    }
}

impl PartyPlayer for Fake {
    fn snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            title: self.title.lock().unwrap().clone()?,
            position: self.position(),
            duration: 3600.0,
            paused: self.paused(),
            busy: false,
        })
    }

    fn set_paused(&self, paused: bool) {
        let position = self.position();
        *self.clock.lock().unwrap() = (position, Instant::now(), paused);
    }

    fn seek(&self, position: f64) {
        let paused = self.paused();
        *self.clock.lock().unwrap() = (position, Instant::now(), paused);
    }
}

async fn wait(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..150 {
        if condition() {
            println!("ok: {what}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs network access to a Syncplay server"]
async fn two_members_stay_in_sync() {
    let server = std::env::var("MOVIEBOX_SYNC_SERVER").unwrap_or(DEFAULT_SERVER.into());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let room = format!("mbxtest-{:x}", stamp as u64);

    let join = |name: &str| {
        let player = Fake::new();
        let status = Arc::new(Mutex::new(Status::default()));
        let seen = status.clone();
        let (leave, left) = tokio::sync::oneshot::channel();
        let options = Options {
            server: server.clone(),
            room: room.clone(),
            name: name.into(),
        };
        let task = tokio::spawn(run(
            options,
            player.clone(),
            move |s| *seen.lock().unwrap() = s,
            left,
        ));
        (player, status, leave, task)
    };

    let (host, host_status, host_leave, host_task) = join("host");
    wait("host connected", || host_status.lock().unwrap().connected).await;
    println!("encrypted: {}", host_status.lock().unwrap().encrypted);
    let (guest, guest_status, _guest_leave, _guest_task) = join("guest");
    wait("both listed", || {
        host_status.lock().unwrap().members.len() == 2
            && guest_status.lock().unwrap().members.len() == 2
    })
    .await;

    let title = Title {
        provider: "moviebox".into(),
        id: "selftest".into(),
        season: 0,
        episode: 0,
        title: "Self test".into(),
    };
    host.play(title.clone(), 100.0);
    wait("guest sees the title", || {
        guest_status.lock().unwrap().title.as_ref() == Some(&title)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;

    guest.play(title.clone(), 0.0);
    wait("guest jumps to the host", || {
        (guest.position() - host.position()).abs() < 4.0 && guest.position() > 90.0
    })
    .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(
        host.position() > 105.0,
        "room dragged back: {}",
        host.position()
    );

    host.set_paused(true);
    wait("guest pauses", || guest.paused()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(host.paused() && guest.paused(), "pause did not hold");

    guest.set_paused(false);
    wait("host resumes", || !host.paused()).await;
    tokio::time::sleep(Duration::from_secs(4)).await;

    guest.seek(900.0);
    wait("host follows the seek", || host.position() > 895.0).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let (a, b) = (host.position(), guest.position());
    println!("after seek: host {a:.1}, guest {b:.1}");
    assert!((a - b).abs() < 4.0 && a > 900.0 && a < 940.0);

    drop(host_leave);
    host_task.await.unwrap();
    wait("guest sees host leave", || {
        guest_status.lock().unwrap().members.len() == 1
    })
    .await;
}
