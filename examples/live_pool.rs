//! Builds the Live Movies pool (`live-movies.json`) from MovieBox's movie feed.
//!
//! ```text
//! cargo run --example live_pool -- --pages 6 --max 60 --epoch 1767225600 > live-movies.json
//! ```
//!
//! Options:
//!   --pages N    feed pages to read (default 5)
//!   --max N      most movies to keep (default 60)
//!   --epoch SECS unix time at which the schedule starts. Keep the epoch and
//!                version of the published file when you only add movies,
//!                otherwise everybody's schedule jumps.
//!   --version N  schedule version, bump it to reshuffle everything (default 1)
//!   --gap SECS   pause between movies (default 120)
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

/// Reads `169m`, `1h 49m` or `2h`. Returns seconds.
fn runtime_secs(text: &str) -> Option<u64> {
    let mut total = 0;
    let mut digits = String::new();
    let mut seen = false;
    for c in text.chars() {
        match c {
            '0'..='9' => digits.push(c),
            'h' | 'H' => {
                total += digits.parse::<u64>().ok()? * 3600;
                digits.clear();
                seen = true;
            }
            'm' | 'M' => {
                total += digits.parse::<u64>().ok()? * 60;
                digits.clear();
                seen = true;
            }
            _ => digits.clear(),
        }
    }
    seen.then_some(total).filter(|&secs| secs > 0)
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let pages: usize = arg("--pages", 5);
    let max: usize = arg("--max", 60);
    let version: u32 = arg("--version", 1);
    let gap_secs: u64 = arg("--gap", 120);
    let default_epoch = moviebox_tui::live_movies::local_unix_now() / 3600 * 3600;
    let epoch: u64 = arg("--epoch", default_epoch);

    let service = MovieBoxService::new();
    let mut seen = HashSet::new();
    let mut movies: Vec<PoolMovie> = Vec::new();

    'pages: for page in 1..=pages {
        let (items, _) = catalog::homepage(&service, "2", page).await?;
        eprintln!("page {page}: {} titles", items.len());
        for item in items {
            if movies.len() >= max {
                break 'pages;
            }
            if item.media_type != MediaType::Movie || !seen.insert(item.id.value.clone()) {
                continue;
            }
            let details =
                match catalog::details(&service, ProviderKind::MovieBox, &item.id.value, false)
                    .await
                {
                    Ok(details) => details,
                    Err(error) => {
                        eprintln!("  skip {}: {}", item.title, error.user_message(ProviderKind::MovieBox));
                        continue;
                    }
                };
            let Some(secs) = details.duration.as_deref().and_then(runtime_secs) else {
                eprintln!("  skip {}: no runtime", item.title);
                continue;
            };
            if !(MIN_RUNTIME_SECS..=MAX_RUNTIME_SECS).contains(&secs) {
                eprintln!("  skip {}: runtime {}m", item.title, secs / 60);
                continue;
            }
            eprintln!("  + {} ({}m)", item.title, secs / 60);
            movies.push(PoolMovie {
                provider: ProviderKind::MovieBox,
                id: item.id.value,
                title: item.title,
                year: item.year.as_deref().and_then(|y| y.parse().ok()),
                runtime_secs: secs,
                poster_url: item.poster_url,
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
        "{} movies, one cycle is {:.1} hours",
        pool.movies.len(),
        pool.cycle_secs() as f64 / 3600.0
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&pool).map_err(|e| e.to_string())?
    );
    Ok(())
}
