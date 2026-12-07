//! Watch parties over the Syncplay protocol (line-delimited JSON, optional TLS).
//!
//! Only the title being watched and play/pause/seek are shared; every member
//! fetches their own stream.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, RootCertStore, pki_types::ServerName};

pub const DEFAULT_SERVER: &str = "syncplay.pl:8999";
/// Marks the Syncplay "file name" as one of our title descriptors.
const PREFIX: &str = "mbx1:";
const MAX_FILE_NAME: usize = 250;
/// How far apart members may drift before the client jumps.
const DRIFT_SECONDS: f64 = 4.0;
/// A local jump larger than this is treated as a seek by the user.
const SEEK_SECONDS: f64 = 3.0;
/// Time a player is given to complete a seek we asked for.
const SETTLE: Duration = Duration::from_secs(3);

/// What is being watched, in a form another member can open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub provider: String,
    pub id: String,
    pub season: usize,
    pub episode: usize,
    pub title: String,
}

impl Title {
    fn same_as(&self, other: &Self) -> bool {
        (&self.provider, &self.id, self.season, self.episode)
            == (&other.provider, &other.id, other.season, other.episode)
    }

    fn encode(&self) -> String {
        let mut copy = self.clone();
        loop {
            let text = format!("{PREFIX}{}", json!(copy));
            // The server truncates long names, which would corrupt the JSON.
            if text.chars().count() <= MAX_FILE_NAME || copy.title.pop().is_none() {
                return text;
            }
        }
    }

    fn decode(name: &str) -> Option<Self> {
        serde_json::from_str(name.strip_prefix(PREFIX)?).ok()
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub title: Title,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    /// Buffering, seeking or at the end: the position says nothing for now.
    pub busy: bool,
}

/// The local player as the party sees it.
pub trait PartyPlayer: Send + Sync + 'static {
    /// None when nothing syncable is loaded.
    fn snapshot(&self) -> Option<Snapshot>;
    fn set_paused(&self, paused: bool);
    fn seek(&self, position: f64);
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Member {
    pub name: String,
    pub title: Option<Title>,
    pub duration: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub connected: bool,
    pub encrypted: bool,
    pub room: String,
    pub name: String,
    pub members: Vec<Member>,
    /// The title the room is currently watching.
    pub title: Option<Title>,
    /// Whether the local player is following the room.
    pub synced: bool,
    pub error: Option<String>,
    /// Set on the final report, once we are out of the room.
    pub left: bool,
}

#[derive(Debug, Clone)]
pub struct Options {
    /// `host:port`
    pub server: String,
    pub room: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Playstate {
    position: f64,
    paused: bool,
    seek: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Pause(bool),
    Seek(f64),
}

struct Expected {
    position: f64,
    paused: bool,
    at: Instant,
}

impl Expected {
    fn position_at(&self, now: Instant) -> f64 {
        if self.paused {
            self.position
        } else {
            self.position + now.duration_since(self.at).as_secs_f64()
        }
    }
}

/// Decides, once per server update, what to do locally and what to report.
#[derive(Default)]
struct Follower {
    expected: Option<Expected>,
    settling_until: Option<Instant>,
    /// Set when we introduced the title, so our position wins.
    lead: bool,
}

struct Step {
    actions: Vec<Action>,
    report: Playstate,
    /// The report is a change made here that the room must adopt.
    changed: bool,
}

impl Follower {
    fn reset(&mut self, lead: bool) {
        *self = Self {
            lead,
            ..Self::default()
        };
    }

    /// `busy` means the player is buffering or seeking. Pause and seek still
    /// travel both ways then; only drift correction waits.
    fn step(
        &mut self,
        local: Option<(f64, bool)>,
        busy: bool,
        room: Playstate,
        by_me: bool,
        awaiting_echo: bool,
        now: Instant,
    ) -> Step {
        // Echoing the room's own state back has no influence on it.
        let mirror = Playstate {
            seek: false,
            ..room
        };
        let step = |actions, report, changed| Step {
            actions,
            report,
            changed,
        };
        let Some((position, paused)) = local else {
            self.expected = None;
            return step(Vec::new(), mirror, false);
        };
        let busy = busy || self.settling_until.is_some_and(|until| now < until);
        let mine = Playstate {
            position,
            paused,
            seek: false,
        };
        let remember = |position, paused| {
            Some(Expected {
                position,
                paused,
                at: now,
            })
        };

        if let Some(expected) = &mut self.expected {
            // The clock stands still while busy, so a stall is not a seek.
            if busy {
                expected.at = now;
            }
            let seek = (position - expected.position_at(now)).abs() > SEEK_SECONDS;
            if seek || paused != expected.paused {
                self.expected = remember(position, paused);
                return step(Vec::new(), Playstate { seek, ..mine }, true);
            }
        } else if busy {
            return step(Vec::new(), mirror, false);
        } else if self.lead {
            self.lead = false;
            self.expected = remember(position, paused);
            return step(Vec::new(), Playstate { seek: true, ..mine }, true);
        }

        // Until the server has acknowledged our change, its state is stale.
        if awaiting_echo {
            self.expected = remember(position, paused);
            return step(Vec::new(), mine, false);
        }

        let joining = self.expected.is_none();
        // Only the member who is ahead moves. Jumping forward would make a slow
        // connection buffer again and fall further behind.
        let ahead = !busy && position - room.position > DRIFT_SECONDS;
        let apart = (position - room.position).abs() > 1.0;
        // A pause by someone else lines everyone up on the same scene.
        let pausing = room.paused && !paused;
        let jump = (joining && apart) || (!by_me && (room.seek || ahead || (pausing && apart)));
        let mut actions = Vec::new();
        if jump {
            actions.push(Action::Seek(room.position));
            self.settling_until = Some(now + SETTLE);
        }
        if paused != room.paused {
            actions.push(Action::Pause(room.paused));
        }
        let position = if jump { room.position } else { position };
        self.expected = remember(position, room.paused);
        let report = if busy {
            mirror
        } else {
            Playstate {
                position,
                paused: room.paused,
                seek: false,
            }
        };
        step(actions, report, false)
    }
}
struct Client {
    status: Status,
    player: Arc<dyn PartyPlayer>,
    sync: Follower,
    announced: Option<(Title, u64)>,
    members: BTreeMap<String, Member>,
    listed: bool,
    ignoring_server: u64,
    ignoring_client: u64,
    rtt: f64,
}

fn unix_time() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn member(name: &str, file: &Value) -> Member {
    Member {
        name: name.to_string(),
        title: file["name"].as_str().and_then(Title::decode),
        duration: file["duration"].as_f64().unwrap_or(0.0),
    }
}

impl Client {
    /// Handles one server message and returns the replies to send.
    fn receive(&mut self, message: &Value) -> Result<Vec<Value>, String> {
        let mut replies = Vec::new();
        if let Some(error) = message.get("Error") {
            return Err(error["message"]
                .as_str()
                .unwrap_or("The server refused the connection.")
                .to_string());
        }
        if let Some(hello) = message.get("Hello") {
            self.status.connected = true;
            if let Some(name) = hello["username"].as_str() {
                self.status.name = name.to_string();
            }
            if let Some(room) = hello["room"]["name"].as_str() {
                self.status.room = room.to_string();
            }
            replies.push(json!({ "List": null }));
        }
        if let Some(list) = message.get("List") {
            if let Some(room) = list[&self.status.room].as_object() {
                self.members = room
                    .iter()
                    .filter(|(name, _)| !name.trim().is_empty())
                    .map(|(name, info)| (name.clone(), member(name, &info["file"])))
                    .collect();
            }
            if !self.listed {
                self.listed = true;
                self.status.title = self
                    .members
                    .values()
                    .filter(|m| m.name != self.status.name)
                    .find_map(|m| m.title.clone());
                // Playback that was already running does not take over a busy room.
                if self.status.title.is_some() {
                    self.announced = self.player.snapshot().map(|s| (s.title, s.duration as u64));
                }
            }
        }
        if let Some(users) = message["Set"]["user"].as_object() {
            for (name, change) in users {
                let here = change["room"]["name"]
                    .as_str()
                    .is_none_or(|room| room == self.status.room);
                if !here || change["event"]["left"] == true {
                    self.members.remove(name);
                    continue;
                }
                if change["event"]["joined"] == true {
                    self.members.entry(name.clone()).or_insert_with(|| Member {
                        name: name.clone(),
                        ..Member::default()
                    });
                }
                if let Some(file) = change.get("file") {
                    let member = member(name, file);
                    if *name != self.status.name && member.title.is_some() {
                        self.status.title = member.title.clone();
                    }
                    self.members.insert(name.clone(), member);
                }
            }
        }
        if let Some(state) = message.get("State") {
            replies.extend(self.announce());
            replies.push(self.state_reply(state, Instant::now()));
        }
        self.status.members = self.members.values().cloned().collect();
        Ok(replies)
    }

    /// Tells the room about a newly started title.
    fn announce(&mut self) -> Vec<Value> {
        if !self.listed {
            return Vec::new();
        }
        let Some(snapshot) = self.player.snapshot() else {
            return Vec::new();
        };
        let current = (snapshot.title.clone(), snapshot.duration as u64);
        if self.announced.as_ref() == Some(&current) {
            return Vec::new();
        }
        let new_title = self
            .announced
            .as_ref()
            .is_none_or(|(title, _)| !title.same_as(&snapshot.title));
        if new_title {
            let lead = self
                .status
                .title
                .as_ref()
                .is_none_or(|room| !room.same_as(&snapshot.title));
            self.sync.reset(lead);
            self.status.title = Some(snapshot.title.clone());
        }
        let file = json!({
            "name": snapshot.title.encode(),
            "duration": snapshot.duration,
            "size": 0,
        });
        self.announced = Some(current);
        self.members
            .insert(self.status.name.clone(), member(&self.status.name, &file));
        vec![json!({ "Set": { "file": file } })]
    }

    fn state_reply(&mut self, state: &Value, now: Instant) -> Value {
        let ignoring = &state["ignoringOnTheFly"];
        if let Some(server) = ignoring["server"].as_u64() {
            self.ignoring_server = server;
            self.ignoring_client = 0;
        } else if ignoring["client"].as_u64() == Some(self.ignoring_client) {
            self.ignoring_client = 0;
        }

        let ping = &state["ping"];
        if let Some(sent) = ping["clientLatencyCalculation"].as_f64() {
            self.rtt = (unix_time() - sent).max(0.0);
        }
        let mut reply_ping = json!({
            "clientLatencyCalculation": unix_time(),
            "clientRtt": self.rtt,
        });
        if let Some(token) = ping.get("latencyCalculation") {
            reply_ping["latencyCalculation"] = token.clone();
        }
        let mut reply = json!({ "ping": reply_ping });

        let playstate = &state["playstate"];
        if let (Some(position), Some(paused)) = (
            playstate["position"].as_f64(),
            playstate["paused"].as_bool(),
        ) {
            let room = Playstate {
                position,
                paused,
                seek: playstate["doSeek"] == true,
            };
            let by_me = playstate["setBy"].as_str() == Some(self.status.name.as_str());
            let local = self.player.snapshot().filter(|s| {
                self.status
                    .title
                    .as_ref()
                    .is_some_and(|room| room.same_as(&s.title))
            });
            self.status.synced = local.is_some();
            let busy = local.as_ref().is_some_and(|s| s.busy);
            let local = local.map(|s| (s.position, s.paused));
            let step = self
                .sync
                .step(local, busy, room, by_me, self.ignoring_client != 0, now);
            for action in step.actions {
                match action {
                    Action::Pause(paused) => self.player.set_paused(paused),
                    Action::Seek(position) => self.player.seek(position),
                }
            }
            if step.changed {
                self.ignoring_client += 1;
            }
            if step.changed || self.ignoring_client == 0 || self.ignoring_server != 0 {
                let mut report = json!({
                    "position": step.report.position,
                    "paused": step.report.paused,
                });
                if step.report.seek {
                    report["doSeek"] = json!(true);
                }
                reply["playstate"] = report;
            }
        }

        if self.ignoring_server != 0 || self.ignoring_client != 0 {
            let mut counters = serde_json::Map::new();
            if self.ignoring_server != 0 {
                counters.insert("server".into(), json!(self.ignoring_server));
                self.ignoring_server = 0;
            }
            if self.ignoring_client != 0 {
                counters.insert("client".into(), json!(self.ignoring_client));
            }
            reply["ignoringOnTheFly"] = Value::Object(counters);
        }
        json!({ "State": reply })
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

async fn send(stream: &mut (impl AsyncWrite + Unpin), message: &Value) -> Result<(), String> {
    stream
        .write_all(format!("{message}\r\n").as_bytes())
        .await
        .map_err(|e| format!("Connection lost: {e}"))
}

/// Connects, upgrading to TLS when the server offers it.
async fn connect(server: &str) -> Result<(Box<dyn Stream>, bool), String> {
    let (host, _) = server
        .rsplit_once(':')
        .ok_or("Server must be written as host:port.")?;
    let mut tcp = TcpStream::connect(server)
        .await
        .map_err(|e| format!("Cannot reach {server}: {e}"))?;
    send(&mut tcp, &json!({ "TLS": { "startTLS": "send" } })).await?;

    // Read byte by byte so that nothing of the TLS handshake is consumed.
    let mut line = Vec::new();
    loop {
        let byte = tcp.read_u8().await.map_err(|e| e.to_string())?;
        if byte == b'\n' {
            break;
        }
        line.push(byte);
        if line.len() > 4096 {
            return Err("Not a Syncplay server.".into());
        }
    }
    let answer: Value =
        serde_json::from_slice(&line).map_err(|_| "Not a Syncplay server.".to_string())?;
    if answer["TLS"]["startTLS"] != "true" {
        return Ok((Box::new(tcp), false));
    }

    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let tls = TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("TLS failed: {e}"))?;
    Ok((Box::new(tls), true))
}

async fn session(
    options: &Options,
    client: &mut Client,
    report: &(impl Fn(Status) + Send),
) -> Result<(), String> {
    const PATIENCE: Duration = Duration::from_secs(20);
    let (stream, encrypted) = tokio::time::timeout(PATIENCE, connect(&options.server))
        .await
        .map_err(|_| "Connection timed out.".to_string())??;
    client.status.encrypted = encrypted;
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();

    let hello = json!({ "Hello": {
        "username": options.name,
        "room": { "name": options.room },
        "version": "1.2.255",
        "realversion": "1.7.0",
        "features": { "chat": false, "readiness": false, "sharedPlaylists": false },
    }});
    send(&mut writer, &hello).await?;

    let mut previous = Status::default();
    loop {
        let line = tokio::time::timeout(PATIENCE, lines.next_line())
            .await
            .map_err(|_| "The server stopped responding.".to_string())?
            .map_err(|e| format!("Connection lost: {e}"))?
            .ok_or("The server closed the connection.")?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = serde_json::from_str(&line)
            .map_err(|_| "The server sent an unreadable message.".to_string())?;
        for reply in client.receive(&message)? {
            send(&mut writer, &reply).await?;
        }
        if client.status != previous {
            previous = client.status.clone();
            report(previous.clone());
        }
    }
}

/// Stays in the room until `leave` fires (or is dropped) or the connection fails.
/// Every change, including the final disconnect, is passed to `report`.
pub async fn run(
    options: Options,
    player: Arc<dyn PartyPlayer>,
    report: impl Fn(Status) + Send,
    leave: oneshot::Receiver<()>,
) {
    let mut client = Client {
        status: Status {
            room: options.room.clone(),
            name: options.name.clone(),
            ..Status::default()
        },
        player,
        sync: Follower::default(),
        announced: None,
        members: BTreeMap::new(),
        listed: false,
        ignoring_server: 0,
        ignoring_client: 0,
        rtt: 0.0,
    };
    report(client.status.clone());
    let error = tokio::select! {
        result = session(&options, &mut client, &report) => result.err(),
        _ = leave => None,
    };
    client.status.connected = false;
    client.status.left = true;
    client.status.synced = false;
    client.status.error = error;
    report(client.status);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(position: f64, paused: bool, seek: bool) -> Playstate {
        Playstate {
            position,
            paused,
            seek,
        }
    }

    #[test]
    fn title_survives_encoding_even_when_very_long() {
        let title = Title {
            provider: "moviebox".into(),
            id: "123".into(),
            season: 1,
            episode: 2,
            title: "é".repeat(400),
        };
        let encoded = title.encode();
        assert!(encoded.chars().count() <= MAX_FILE_NAME);
        assert!(Title::decode(&encoded).unwrap().same_as(&title));
        assert_eq!(Title::decode("holiday.mkv"), None);
    }

    /// Drives a follower with one update per second.
    struct Rig(Follower, Instant);

    impl Rig {
        fn new() -> Self {
            Self(Follower::default(), Instant::now())
        }

        fn at(&mut self, second: u64, local: (f64, bool), busy: bool, room: Playstate) -> Step {
            let now = self.1 + Duration::from_secs(second);
            self.0.step(Some(local), busy, room, false, false, now)
        }
    }

    #[test]
    fn idle_member_only_mirrors_the_room() {
        let state = room(90.0, true, true);
        let step = Follower::default().step(None, false, state, false, false, Instant::now());
        assert!(step.actions.is_empty() && !step.changed);
        assert_eq!(step.report, room(90.0, true, false));
    }

    #[test]
    fn joiner_jumps_to_the_room_and_leader_moves_it() {
        let mut joiner = Rig::new();
        let step = joiner.at(0, (0.0, false), false, room(300.0, true, false));
        assert_eq!(step.actions, [Action::Seek(300.0), Action::Pause(true)]);
        assert!(!step.changed);

        let mut leader = Rig::new();
        leader.0.reset(true);
        let step = leader.at(0, (40.0, false), false, room(0.0, true, false));
        assert!(step.actions.is_empty() && step.changed);
        assert_eq!(step.report, room(40.0, false, true));
    }

    #[test]
    fn local_changes_are_reported_and_remote_ones_applied() {
        let mut rig = Rig::new();
        rig.at(0, (10.0, false), false, room(10.0, false, false));

        let step = rig.at(1, (11.0, false), false, room(11.0, false, false));
        assert!(step.actions.is_empty() && !step.changed);

        let step = rig.at(2, (12.0, true), false, room(12.0, false, false));
        assert!(step.changed && step.report.paused && !step.report.seek);

        let step = rig.at(3, (200.0, true), false, room(12.0, true, false));
        assert!(step.changed && step.report.seek);

        let step = rig.at(4, (200.0, true), false, room(50.0, false, true));
        assert_eq!(step.actions, [Action::Seek(50.0), Action::Pause(false)]);

        // Still seeking several seconds later: not a seek by the user.
        for second in 5..12 {
            let step = rig.at(second, (50.0, false), true, room(55.0, false, false));
            assert!(step.actions.is_empty() && !step.changed);
        }
    }

    #[test]
    fn a_busy_player_still_sends_and_receives_pause_and_seek() {
        let mut rig = Rig::new();
        rig.at(0, (10.0, false), false, room(10.0, false, false));

        let step = rig.at(1, (10.0, true), true, room(11.0, false, false));
        assert!(step.changed && step.report.paused);

        let step = rig.at(2, (500.0, true), true, room(11.0, true, false));
        assert!(step.changed && step.report.seek);

        let step = rig.at(3, (500.0, true), true, room(500.0, false, false));
        assert_eq!(step.actions, [Action::Pause(false)]);
    }

    #[test]
    fn a_remote_pause_lines_up_even_a_slow_member() {
        let mut rig = Rig::new();
        rig.at(0, (10.0, false), false, room(10.0, false, false));
        let step = rig.at(1, (11.0, false), false, room(16.0, true, false));
        assert_eq!(step.actions, [Action::Seek(16.0), Action::Pause(true)]);
    }

    #[test]
    fn only_the_member_who_is_ahead_moves() {
        let mut slow = Rig::new();
        slow.at(0, (10.0, false), false, room(10.0, false, false));
        let step = slow.at(1, (11.0, false), false, room(30.0, false, false));
        assert!(step.actions.is_empty());

        let mut fast = Rig::new();
        fast.at(0, (30.0, false), false, room(30.0, false, false));
        let step = fast.at(1, (31.0, false), false, room(20.0, false, false));
        assert_eq!(step.actions, [Action::Seek(20.0)]);
    }
}
