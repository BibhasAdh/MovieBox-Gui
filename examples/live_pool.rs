//! Builds the Live Movies pool (`live-movies.json`) from MovieBox's movie feed.
//!
//! ```text
//! cargo run --example live_pool -- --pages 8 --max 40 --epoch 1767225600 > live-movies.json
//! ```
//!
//! Only English-language movies made in the United States are kept, CAM
//! recordings are dropped, and each movie is matched to its 4KHDHub page so
//! the app can play the 1440p/2160p encodes that MovieBox does not have.
//!
//! Options:
//!   --pages N      feed pages to read (default 8)
//!   --max N        most movies to keep (default 40)
//!   --country S    keep movies whose country list contains S (default
//!                  "United States"; "any" turns the filter off)
//!   --language S   keep movies whose first listed language is S (default
//!                  "English", so "English, Spanish" counts)
//!   --no-fourk     skip the 4KHDHub lookup
//!   --require-fourk keep only movies that have a 4KHDHub match. Favours real
//!                  releases over TV films and guarantees a high-quality source.
//!   --epoch SECS   unix time at which the schedule starts. Keep the epoch and
//!                  version of the published file when you only add movies,
//!                  otherwise everybody's schedule jumps.
//!   --version N    schedule version, bump it to reshuffle everything (default 1)
//!   --gap SECS     pause between movies (default 120)
//!
//! Progress goes to stderr, the JSON to stdout.

use moviebox_tui::engine::catalog;
use moviebox_tui::live_movies::{Pool, PoolMovie};
use moviebox_tui::providers::models::{MediaType, ProviderKind};
use moviebox_tui::service::MovieBoxService;
use std::collections::HashSet;

const MIN_RUNTIME_SECS: u64 = 60 * 60;
const MAX_RUNTIME_SECS: u64 = 4 * 60 * 60;

fn arg<T: std::str::FromStr>(name: &str, default: T) -> T {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

/// Lowercase letters and digits only, so "Spider-Man: Homecoming" matches
/// "Spider Man Homecoming".
fn normalize(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Finds the movie on 4KHDHub: same title and same year, or nothing.
async fn find_fourk(service: &MovieBoxService, title: &str, year: Option<u32>) -> Option<String> {
    let items = catalog::search(service, ProviderKind::FourKHdHub, title, 1, false)
        .await
        .ok()?;
    let wanted = normalize(title);
    items
        .into_iter()
        .find(|item| {
            item.media_type == MediaType::Movie
                && normalize(&item.title) == wanted
                && year.is_none_or(|y| item.year.as_deref() == Some(y.to_string().as_str()))
        })
        .map(|item| item.id.value)
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let pages: usize = arg("--pages", 8);
    let max: usize = arg("--max", 40);
    let version: u32 = arg("--version", 1);
    let gap_secs: u64 = arg("--gap", 120);
    let country: String = arg("--country", "United States".to_string());
    let language: String = arg("--language", "English".to_string());
    let default_epoch = moviebox_tui::live_movies::local_unix_now() / 3600 * 3600;
    let epoch: u64 = arg("--epoch", default_epoch);
    let require_fourk = flag("--require-fourk");
    let want_fourk = require_fourk || !flag("--no-fourk");

    let service = MovieBoxService::new();
    let mut seen = HashSet::new();
    let mut movies: Vec<PoolMovie> = Vec::new();

    'pages: for page in 1..=pages {
        let (items, _) = catalog::homepage(&service, "2", page).await?;
        eprintln!("page {page}: {} titles, {} kept so far", items.len(), movies.len());
        for item in items {
            if movies.len() >= max {
                break 'pages;
            }
            if item.media_type != MediaType::Movie || !seen.insert(item.id.value.clone()) {
                continue;
            }
            let json = match service.client.get_details(&item.id.value).await {
                Ok(json) => json,
                Err(error) => {
                    eprintln!("  skip {}: {error}", item.title);
                    continue;
                }
            };
            let subject = json.get("subject").unwrap_or(&json);
            let text = |key: &str| subject.get(key).and_then(|v| v.as_str()).unwrap_or("");

            if subject.get("subjectType").and_then(|v| v.as_u64()) != Some(1) {
                continue;
            }
            if subject.get("isCam").and_then(|v| v.as_bool()) == Some(true) {
                eprintln!("  skip {}: CAM recording", item.title);
                continue;
            }
            // The first language listed is the one the movie is in; the rest are
            // secondary ("English, Japanese, Xhosa" is still an English movie).
            let primary = text("language").split(',').next().unwrap_or("").trim();
            if !primary.eq_ignore_ascii_case(&language) {
                eprintln!("  skip {}: language {:?}", item.title, text("language"));
                continue;
            }
            if !country.eq_ignore_ascii_case("any")
                && !text("countryName")
                    .split(',')
                    .any(|c| c.trim().eq_ignore_ascii_case(&country))
            {
                eprintln!("  skip {}: country {:?}", item.title, text("countryName"));
                continue;
            }
            let Some(secs) = subject.get("durationSeconds").and_then(|v| v.as_u64()) else {
                eprintln!("  skip {}: no runtime", item.title);
                continue;
            };
            if !(MIN_RUNTIME_SECS..=MAX_RUNTIME_SECS).contains(&secs) {
                eprintln!("  skip {}: runtime {}m", item.title, secs / 60);
                continue;
            }

            let year = item
                .year
                .as_deref()
                .and_then(|y| y.parse().ok())
                .or_else(|| text("releaseDate").get(..4).and_then(|y| y.parse().ok()));
            let fourk_id = if want_fourk {
                find_fourk(&service, &item.title, year).await
            } else {
                None
            };
            if require_fourk && fourk_id.is_none() {
                eprintln!("  skip {}: not on 4KHDHub", item.title);
                continue;
            }
            eprintln!(
                "  + {} ({}m){}",
                item.title,
                secs / 60,
                if fourk_id.is_some() { "  [4KHDHub]" } else { "" }
            );
            movies.push(PoolMovie {
                provider: ProviderKind::MovieBox,
                id: item.id.value,
                title: item.title,
                year,
                runtime_secs: secs,
                poster_url: item.poster_url,
                fourk_id,
            });
        }
    }

    if movies.is_empty() {
        return Err("no movies found".into());
    }
    // Sorted so regenerating from the same feed gives a byte-identical file.
    movies.sort_by(|a, b| a.id.cmp(&b.id));
    let pool = Pool {
        version,
        epoch,
        gap_secs,
        movies,
    };
    eprintln!(
        "{} movies ({} with a 4KHDHub match), one cycle is {:.1} hours",
        pool.movies.len(),
        pool.movies.iter().filter(|m| m.fourk_id.is_some()).count(),
        pool.cycle_secs() as f64 / 3600.0
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&pool).map_err(|e| e.to_string())?
    );
    Ok(())
}
