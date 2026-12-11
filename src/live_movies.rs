//! Shared "live TV" schedule of movies.
//!
//! The schedule is a pure function of a movie [`Pool`] and the wall clock, so
//! every client that loads the same pool and has the same time computes the
//! same movie and playback offset. No server is involved.
//!
//! Movies are laid end to end (with a gap between them) starting at the pool's
//! `epoch`. Each pass through the whole pool is a "cycle" and gets its own
//! deterministic shuffle, so the order changes from cycle to cycle.
//!
//! The PRNG is hand-rolled on purpose: the output must never change across
//! platforms or dependency upgrades, or clients would disagree.

use crate::providers::models::{ProviderKind, Release};
use serde::{Deserialize, Serialize};

const DEFAULT_GAP_SECS: u64 = 120;

fn default_gap() -> u64 {
    DEFAULT_GAP_SECS
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolMovie {
    pub provider: ProviderKind,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    /// Runtime in seconds. `MediaDetails.duration` only has minute precision.
    pub runtime_secs: u64,
    #[serde(default)]
    pub poster_url: Option<String>,
    /// The same movie's 4KHDHub page id, which carries the 1440p and 2160p
    /// encodes. MovieBox tops out at 1080p. Absent when 4KHDHub has no match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fourk_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    /// Bumping this reshuffles every cycle, so it also acts as a schedule reset.
    pub version: u32,
    /// Unix seconds at which cycle 0 starts.
    pub epoch: u64,
    /// Pause between two movies, in seconds.
    #[serde(default = "default_gap")]
    pub gap_secs: u64,
    pub movies: Vec<PoolMovie>,
}

/// One scheduled showing of a movie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slot {
    pub movie: PoolMovie,
    /// Unix seconds when the movie starts.
    pub start: u64,
    /// Unix seconds when the movie ends (the gap after it is not included).
    pub end: u64,
}

impl Slot {
    /// Seconds into the movie at `now`; zero if it has not started yet.
    pub fn offset(&self, now: u64) -> u64 {
        now.saturating_sub(self.start)
    }

    /// Whether the movie is on air at `now`.
    pub fn is_live(&self, now: u64) -> bool {
        self.start <= now && now < self.end
    }
}

impl Pool {
    /// Movies that can actually be scheduled, in a canonical order that does not
    /// depend on how the file lists them.
    fn canonical(&self) -> Vec<&PoolMovie> {
        let mut movies: Vec<&PoolMovie> =
            self.movies.iter().filter(|m| m.runtime_secs > 0).collect();
        movies.sort_by(|a, b| {
            a.id.cmp(&b.id)
                .then_with(|| format!("{:?}", a.provider).cmp(&format!("{:?}", b.provider)))
        });
        movies.dedup_by(|a, b| a.id == b.id && a.provider == b.provider);
        movies
    }

    /// Length of one full cycle in seconds, or zero for an empty pool.
    pub fn cycle_secs(&self) -> u64 {
        self.canonical()
            .iter()
            .map(|m| m.runtime_secs + self.gap_secs)
            .sum()
    }

    /// The first `count` showings that have not ended at `now`: the one on air
    /// (or, during a gap, the next to start), followed by the ones after it.
    pub fn upcoming(&self, now: u64, count: usize) -> Vec<Slot> {
        let canonical = self.canonical();
        let cycle_len: u64 = canonical
            .iter()
            .map(|m| m.runtime_secs + self.gap_secs)
            .sum();
        if canonical.is_empty() || cycle_len == 0 || count == 0 {
            return Vec::new();
        }

        let mut cycle = now.saturating_sub(self.epoch) / cycle_len;
        let mut slots = Vec::with_capacity(count);
        while slots.len() < count {
            let mut start = self.epoch.saturating_add(cycle.saturating_mul(cycle_len));
            for movie in shuffled(&canonical, self.version, cycle) {
                let end = start + movie.runtime_secs;
                if end > now {
                    slots.push(Slot {
                        movie: movie.clone(),
                        start,
                        end,
                    });
                    if slots.len() == count {
                        break;
                    }
                }
                start = end + self.gap_secs;
            }
            cycle += 1;
        }
        slots
    }

    /// The showing on air at `now`, or the next one if `now` falls in a gap.
    pub fn now_playing(&self, now: u64) -> Option<Slot> {
        self.upcoming(now, 1).into_iter().next()
    }
}

/// Biggest file worth streaming. Full remuxes run to 50-90 GB and cannot be
/// streamed over a normal connection, so they are only chosen as a last resort.
const MAX_STREAM_BYTES: u64 = 25 * 1024 * 1024 * 1024;

fn is_dolby_vision(release: &Release) -> bool {
    release
        .filename
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| matches!(token, "dv" | "dovi" | "dolby"))
}

/// Extended, director's and similar cuts, whose runtime differs from the standard one.
fn is_alternate_cut(release: &Release) -> bool {
    release
        .filename
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| {
            matches!(
                token,
                "extended" | "unrated" | "uncut" | "director" | "directors" | "cut" | "redux"
            )
        })
}

/// The release to play for a scheduled movie: the highest resolution, then the
/// biggest file (best bitrate) that is still streamable.
///
/// Every viewer applies the same rule to the same list, so they normally end up
/// on the same file and therefore the same cut of the movie. Dolby Vision
/// encodes are skipped when a plain one exists at that resolution, because mpv
/// can render some DV profiles with wrong colours.
pub fn best_release(releases: &[Release]) -> Option<&Release> {
    ranked_releases(releases).into_iter().next()
}

/// Every release, best first, using the rule described on [`best_release`].
/// Callers try them in order, so one dead mirror does not end playback.
///
/// Ranking, in order of importance:
/// 1. the standard cut (the pool's runtime is the standard cut; a longer cut
///    would play past the schedule),
/// 2. the highest resolution,
/// 3. not Dolby Vision,
/// 4. a streamable size (under the cap), biggest first, since that is the best
///    bitrate; oversized files come last, smallest first,
/// 5. the filename, so the order never depends on how the list arrived.
pub fn ranked_releases(releases: &[Release]) -> Vec<&Release> {
    let size = |r: &Release| r.size_bytes.unwrap_or(0);
    let mut ranked: Vec<&Release> = releases.iter().collect();
    ranked.sort_by(|a, b| {
        let key = |r: &Release| {
            let oversized = size(r) > MAX_STREAM_BYTES;
            (
                is_alternate_cut(r),
                std::cmp::Reverse(r.resolution_u64()),
                is_dolby_vision(r),
                oversized,
                // Streamable files: biggest first. Oversized ones: smallest first.
                if oversized {
                    size(r) as i128
                } else {
                    -(size(r) as i128)
                },
            )
        };
        key(a)
            .cmp(&key(b))
            .then_with(|| a.filename.cmp(&b.filename))
    });
    ranked
}

const DEFAULT_POOL_URL: &str =
    "https://raw.githubusercontent.com/BibhasAdh/MovieBox-Gui/main/live-movies.json";

/// Where the pool is downloaded from. `MOVIEBOX_LIVE_POOL_URL` overrides it.
pub fn pool_url() -> String {
    std::env::var("MOVIEBOX_LIVE_POOL_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_POOL_URL.to_string())
}

fn pool_path() -> Option<std::path::PathBuf> {
    crate::config::data_dir().map(|dir| dir.join("live_movies.json"))
}

/// The unix time this machine believes it is.
pub fn local_unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Shifts a local clock reading by the measured skew.
pub fn corrected(local_now: u64, skew_secs: i64) -> u64 {
    local_now.saturating_add_signed(skew_secs)
}

#[derive(Debug, Clone)]
pub struct LoadedPool {
    pub pool: Pool,
    /// Server time minus local time, in seconds. Zero when it could not be
    /// measured (offline, or no `Date` header).
    pub skew_secs: i64,
    pub from_cache: bool,
}

fn validate(pool: &Pool) -> Result<(), String> {
    if pool.canonical().is_empty() {
        return Err("the live movie pool has no usable movies".into());
    }
    Ok(())
}

/// Downloads the pool, falling back to the last good copy when offline.
pub async fn load_pool() -> Result<LoadedPool, String> {
    let fetched = fetch_pool().await;
    match fetched {
        Ok(loaded) => Ok(loaded),
        Err(fetch_error) => {
            log::warn!("live movie pool download failed: {fetch_error}");
            let path = pool_path().ok_or_else(|| fetch_error.clone())?;
            let bytes = std::fs::read(&path).map_err(|_| fetch_error.clone())?;
            let pool: Pool = serde_json::from_slice(&bytes).map_err(|_| fetch_error.clone())?;
            validate(&pool).map_err(|_| fetch_error)?;
            Ok(LoadedPool {
                pool,
                skew_secs: 0,
                from_cache: true,
            })
        }
    }
}

async fn fetch_pool() -> Result<LoadedPool, String> {
    let client = crate::net::http_client_builder()
        .user_agent(crate::net::APP_HTTP_USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let before = local_unix_now();
    let response = client
        .get(pool_url())
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send()
        .await
        .map_err(|e| format!("could not reach the live movie schedule: {e}"))?;
    let after = local_unix_now();
    if !response.status().is_success() {
        return Err(format!(
            "live movie schedule returned HTTP {}",
            response.status()
        ));
    }
    let server_time = response
        .headers()
        .get(reqwest::header::DATE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_http_date);
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    let pool: Pool = serde_json::from_slice(&bytes)
        .map_err(|e| format!("live movie schedule is malformed: {e}"))?;
    validate(&pool)?;

    if let Some(path) = pool_path()
        && let Err(error) = crate::cache::atomic_write_file(&path, &bytes)
    {
        log::warn!("could not save the live movie pool: {error}");
    }

    // Compare against the midpoint of the request so latency doesn't read as skew.
    let skew_secs = server_time
        .map(|server| server as i64 - ((before + after) / 2) as i64)
        .unwrap_or(0);
    Ok(LoadedPool {
        pool,
        skew_secs,
        from_cache: false,
    })
}

/// Parses an HTTP `Date` header such as `Sun, 06 Nov 1994 08:49:37 GMT`.
pub fn parse_http_date(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 6 || parts[5] != "GMT" {
        return None;
    }
    let day: i64 = parts[1].parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|name| *name == parts[2])? as i64
        + 1;
    let year: i64 = parts[3].parse().ok()?;
    let mut clock = parts[4].split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next()?.parse().ok()?;
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    // Days since 1970-01-01 (Howard Hinnant's civil-from-days inverse).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;

    u64::try_from(days * 86_400 + hour * 3_600 + minute * 60 + second).ok()
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Fisher-Yates shuffle seeded by `(version, cycle)`.
fn shuffled<'a>(movies: &[&'a PoolMovie], version: u32, cycle: u64) -> Vec<&'a PoolMovie> {
    let mut order = movies.to_vec();
    let mut state = u64::from(version).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ cycle;
    for i in (1..order.len()).rev() {
        let j = (splitmix64(&mut state) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie(id: &str, runtime_secs: u64) -> PoolMovie {
        PoolMovie {
            provider: ProviderKind::MovieBox,
            id: id.to_string(),
            title: format!("Movie {id}"),
            year: None,
            runtime_secs,
            poster_url: None,
            fourk_id: None,
        }
    }

    fn release(quality: &str, size_gb: f64, filename: &str) -> Release {
        Release {
            provider: ProviderKind::FourKHdHub,
            quality: Some(quality.to_string()),
            codec: None,
            language: None,
            size_bytes: Some((size_gb * 1024.0 * 1024.0 * 1024.0) as u64),
            season: None,
            episode: None,
            filename: filename.to_string(),
            mirrors: Vec::new(),
            resource_id: None,
        }
    }

    #[test]
    fn best_release_takes_the_highest_resolution() {
        let releases = [
            release("1080p", 9.0, "a.1080p.mkv"),
            release("2160p", 12.0, "a.2160p.mkv"),
            release("720p", 2.0, "a.720p.mkv"),
        ];
        assert_eq!(best_release(&releases).unwrap().filename, "a.2160p.mkv");
    }

    #[test]
    fn best_release_prefers_the_biggest_streamable_file() {
        let releases = [
            release("2160p", 9.0, "small.mkv"),
            release("2160p", 17.0, "big.mkv"),
            release("2160p", 90.0, "remux.mkv"),
        ];
        // The 90 GB remux is over the streaming cap.
        assert_eq!(best_release(&releases).unwrap().filename, "big.mkv");
    }

    #[test]
    fn best_release_takes_the_smallest_when_everything_is_huge() {
        let releases = [
            release("2160p", 90.0, "remux.mkv"),
            release("2160p", 51.0, "bluray.mkv"),
        ];
        assert_eq!(best_release(&releases).unwrap().filename, "bluray.mkv");
    }

    #[test]
    fn best_release_avoids_dolby_vision_when_it_can() {
        let releases = [
            release("2160p", 17.0, "Movie.2160p.DV.HDR.H.265.mkv"),
            release("2160p", 11.0, "Movie.2160p.HDR.H.265.mkv"),
        ];
        assert_eq!(
            best_release(&releases).unwrap().filename,
            "Movie.2160p.HDR.H.265.mkv"
        );
        // But it still plays DV if that is all there is.
        let only_dv = [release("2160p", 17.0, "Movie.2160p.DV.H.265.mkv")];
        assert!(best_release(&only_dv).is_some());
    }

    #[test]
    fn best_release_prefers_the_standard_cut() {
        let releases = [
            release("2160p", 20.0, "Avatar.2009.Extended.Cut.2160p.mkv"),
            release("2160p", 18.0, "Avatar.2009.Directors.Cut.2160p.mkv"),
            release("1080p", 9.0, "Avatar.2009.1080p.mkv"),
        ];
        // A 1080p standard cut beats a 2160p extended one: the schedule's
        // runtime is the standard cut, so position would be wrong otherwise.
        assert_eq!(best_release(&releases).unwrap().filename, "Avatar.2009.1080p.mkv");

        // With no standard cut available it still plays the extended one.
        let only_extended = [release("2160p", 20.0, "Avatar.2009.Extended.2160p.mkv")];
        assert!(best_release(&only_extended).is_some());
    }

    #[test]
    fn best_release_ignores_list_order() {
        let mut releases = vec![
            release("1080p", 5.0, "b.mkv"),
            release("1080p", 5.0, "a.mkv"),
            release("1080p", 5.0, "c.mkv"),
        ];
        let first = best_release(&releases).unwrap().filename.clone();
        releases.reverse();
        assert_eq!(best_release(&releases).unwrap().filename, first);
        assert!(best_release(&[]).is_none());
    }

    fn pool() -> Pool {
        Pool {
            version: 1,
            epoch: 1_000_000,
            gap_secs: 60,
            movies: vec![
                movie("a", 6000),
                movie("b", 7200),
                movie("c", 5400),
                movie("d", 8000),
            ],
        }
    }

    #[test]
    fn same_inputs_give_the_same_schedule() {
        let now = 1_000_000 + 12_345;
        assert_eq!(pool().upcoming(now, 6), pool().upcoming(now, 6));
    }

    #[test]
    fn file_order_does_not_matter() {
        let mut shuffled_pool = pool();
        shuffled_pool.movies.reverse();
        let now = 1_000_000 + 99_999;
        assert_eq!(pool().upcoming(now, 8), shuffled_pool.upcoming(now, 8));
    }

    #[test]
    fn slots_are_contiguous_with_the_gap() {
        let slots = pool().upcoming(1_000_000, 8);
        for pair in slots.windows(2) {
            assert_eq!(pair[1].start, pair[0].end + 60);
        }
    }

    #[test]
    fn offset_follows_the_clock() {
        let p = pool();
        let first = p.now_playing(1_000_000).unwrap();
        assert_eq!(first.start, 1_000_000);
        assert_eq!(first.offset(1_000_000 + 1234), 1234);
        assert!(first.is_live(1_000_000 + 1234));
    }

    #[test]
    fn a_gap_reports_the_next_movie_with_zero_offset() {
        let p = pool();
        let first = p.now_playing(1_000_000).unwrap();
        let in_gap = first.end + 10;
        let next = p.now_playing(in_gap).unwrap();
        assert_eq!(next.start, first.end + 60);
        assert_eq!(next.offset(in_gap), 0);
        assert!(!next.is_live(in_gap));
        assert_ne!(next.movie.id, first.movie.id);
    }

    #[test]
    fn every_cycle_plays_every_movie_once() {
        let p = pool();
        let cycle = p.cycle_secs();
        assert_eq!(cycle, 6000 + 7200 + 5400 + 8000 + 4 * 60);
        for c in 0..4 {
            let now = p.epoch + c * cycle;
            let mut ids: Vec<String> = p
                .upcoming(now, 4)
                .into_iter()
                .map(|s| s.movie.id)
                .collect();
            ids.sort();
            assert_eq!(ids, ["a", "b", "c", "d"], "cycle {c}");
        }
    }

    #[test]
    fn cycle_rollover_is_seamless() {
        let p = pool();
        let cycle = p.cycle_secs();
        // The last gap of a cycle points at the first movie of the next one,
        // which starts exactly on the cycle boundary.
        let in_last_gap = p.now_playing(p.epoch + cycle - 1).unwrap();
        assert_eq!(in_last_gap.start, p.epoch + cycle);
        assert!(!in_last_gap.is_live(p.epoch + cycle - 1));
        let after = p.now_playing(p.epoch + cycle).unwrap();
        assert_eq!(after, in_last_gap);
        assert!(after.is_live(p.epoch + cycle));
    }

    #[test]
    fn cycles_are_reshuffled() {
        let p = pool();
        let cycle = p.cycle_secs();
        let orders: Vec<Vec<String>> = (0..6)
            .map(|c| {
                p.upcoming(p.epoch + c * cycle, 4)
                    .into_iter()
                    .map(|s| s.movie.id)
                    .collect()
            })
            .collect();
        assert!(orders.iter().any(|o| o != &orders[0]));
    }

    #[test]
    fn before_the_epoch_starts_at_the_epoch() {
        let p = pool();
        let first = p.now_playing(0).unwrap();
        assert_eq!(first.start, p.epoch);
        assert_eq!(first.offset(0), 0);
    }

    #[test]
    fn unusable_movies_are_ignored() {
        let mut p = pool();
        p.movies.push(movie("zero", 0));
        p.movies.push(movie("a", 6000));
        assert_eq!(p.cycle_secs(), pool().cycle_secs());
    }

    #[test]
    fn parses_http_dates() {
        // The example from RFC 9110.
        assert_eq!(
            parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(784_111_777)
        );
        assert_eq!(
            parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"),
            Some(0)
        );
        // 2024 is a leap year.
        assert_eq!(
            parse_http_date("Fri, 01 Mar 2024 00:00:00 GMT"),
            Some(1_709_251_200)
        );
        assert_eq!(parse_http_date("garbage"), None);
        assert_eq!(parse_http_date("Sun, 06 Nov 1994 08:49:37 PST"), None);
        assert_eq!(parse_http_date("Sun, 06 Foo 1994 08:49:37 GMT"), None);
    }

    #[test]
    fn skew_correction_moves_the_clock_both_ways() {
        assert_eq!(corrected(1000, 30), 1030);
        assert_eq!(corrected(1000, -30), 970);
        assert_eq!(corrected(10, -30), 0);
    }

    #[test]
    fn clients_with_skewed_clocks_agree_after_correction() {
        let p = pool();
        let true_now = 1_000_000 + 50_000;
        // One client's clock runs 90 s fast, another's 40 s slow.
        let fast = corrected(true_now + 90, -90);
        let slow = corrected(true_now - 40, 40);
        assert_eq!(p.now_playing(fast), p.now_playing(slow));
    }

    #[test]
    fn pool_json_round_trips_with_defaults() {
        let json = r#"{"version":2,"epoch":5,"movies":[
            {"provider":"moviebox","id":"1","title":"A","runtime_secs":100}]}"#;
        let pool: Pool = serde_json::from_str(json).unwrap();
        assert_eq!(pool.gap_secs, DEFAULT_GAP_SECS);
        assert_eq!(pool.movies[0].year, None);
    }

    #[test]
    fn empty_pool_has_no_schedule() {
        let p = Pool {
            version: 1,
            epoch: 0,
            gap_secs: 60,
            movies: Vec::new(),
        };
        assert!(p.now_playing(123).is_none());
        assert!(p.upcoming(123, 5).is_empty());
    }

    #[test]
    fn shuffle_output_is_pinned() {
        // Guards against accidental changes to the PRNG or shuffle, which would
        // make clients on different versions disagree about the schedule.
        let ids: Vec<String> = pool()
            .upcoming(1_000_000, 4)
            .into_iter()
            .map(|s| s.movie.id)
            .collect();
        assert_eq!(ids, ["c", "d", "b", "a"]);
    }
}
