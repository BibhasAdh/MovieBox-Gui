//! YouTube through the `yt-dlp` command line tool, found on `PATH`.
//!
//! Streams are not resolved here: the player is given the watch page and runs
//! `yt-dlp` itself, because YouTube's media links are short lived.

use std::time::Duration;

use serde_json::Value;

use crate::providers::models::{
    CatalogItem, MediaDetails, MediaType, ProviderError, ProviderKind, ProviderMediaId, Release,
    SourceMirror,
};

const TIMEOUT: Duration = Duration::from_secs(60);
const RESULTS: usize = 40;

pub fn is_youtube_url(url: &str) -> bool {
    url.starts_with("https://www.youtube.com/watch?")
}

fn watch_url(id: &str) -> Result<String, ProviderError> {
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        Ok(format!("https://www.youtube.com/watch?v={id}"))
    } else {
        Err(ProviderError::NotFound)
    }
}

async fn ytdlp(target: &str, extra: &[&str]) -> Result<Value, ProviderError> {
    let program = crate::player::find_in_path("yt-dlp").ok_or_else(|| {
        ProviderError::Unavailable("YouTube needs yt-dlp, which was not found.".into())
    })?;
    let mut command = tokio::process::Command::new(program);
    command
        .args([
            "--dump-single-json",
            "--no-warnings",
            "--socket-timeout",
            "20",
        ])
        .args(extra)
        .arg("--")
        .arg(target)
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    command.creation_flags(crate::player::CREATE_NO_WINDOW);

    let output = tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| ProviderError::Network("YouTube took too long to answer.".into()))?
        .map_err(|e| ProviderError::Unavailable(format!("yt-dlp could not start: {e}")))?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        let reason = errors
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("ERROR: "))
            .unwrap_or("yt-dlp failed.");
        return Err(ProviderError::Unavailable(reason.to_string()));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| ProviderError::Parsing(e.to_string()))
}

fn thumbnail(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn parse_results(found: &Value) -> Vec<CatalogItem> {
    found["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = text(entry, "id")?;
            // Channels and playlists also turn up and cannot be played here.
            watch_url(&id).ok().filter(|_| id.len() == 11)?;
            Some(CatalogItem {
                title: text(entry, "title")?,
                media_type: MediaType::Movie,
                year: text(entry, "channel"),
                poster_url: Some(thumbnail(&id)),
                season_count: None,
                id: ProviderMediaId {
                    provider: ProviderKind::YouTube,
                    value: id,
                },
            })
        })
        .collect()
}

pub async fn search(query: &str, page: usize) -> Result<Vec<CatalogItem>, ProviderError> {
    if page > 1 {
        return Ok(Vec::new());
    }
    let found = ytdlp(&format!("ytsearch{RESULTS}:{query}"), &["--flat-playlist"]).await?;
    Ok(parse_results(&found))
}

async fn video(id: &str) -> Result<Value, ProviderError> {
    ytdlp(&watch_url(id)?, &["--no-playlist"]).await
}

pub async fn details(id: &str) -> Result<MediaDetails, ProviderError> {
    let video = video(id).await?;
    let duration = video["duration"].as_u64().map(|s| match s / 3600 {
        0 => format!("{}m {}s", s / 60, s % 60),
        hours => format!("{hours}h {}m", s / 60 % 60),
    });
    Ok(MediaDetails {
        id: ProviderMediaId {
            provider: ProviderKind::YouTube,
            value: id.to_string(),
        },
        title: text(&video, "title").ok_or(ProviderError::NotFound)?,
        media_type: MediaType::Movie,
        year: text(&video, "upload_date").and_then(|d| d.get(..4).map(str::to_string)),
        description: text(&video, "description"),
        tagline: None,
        imdb_rating: None,
        // The channel stands where a film would credit its director.
        director: text(&video, "channel"),
        stars: None,
        prints: None,
        audios: None,
        poster_url: Some(thumbnail(id)),
        duration,
        genres: video["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(str::to_string))
            .collect(),
        seasons: Vec::new(),
        dubs: Vec::new(),
    })
}

/// One release per picture height the video offers.
fn parse_releases(video: &Value, url: &str) -> Vec<Release> {
    let mut heights: Vec<u64> = video["formats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["vcodec"].as_str().is_some_and(|c| c != "none"))
        // The shorter side, so that vertical videos are not labelled 1920p.
        .filter_map(|f| Some(f["height"].as_u64()?.min(f["width"].as_u64()?)))
        .filter(|&h| h >= 144)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();

    let title = text(video, "title").unwrap_or_else(|| "YouTube video".into());
    heights
        .into_iter()
        .map(|height| Release {
            provider: ProviderKind::YouTube,
            filename: format!("{title} {height}p"),
            quality: Some(format!("{height}p")),
            codec: None,
            language: None,
            size_bytes: None,
            season: None,
            episode: None,
            mirrors: vec![SourceMirror {
                label: "YouTube".into(),
                resolver_url: url.to_string(),
                headers: Vec::new(),
                direct_file: false,
            }],
            resource_id: None,
        })
        .collect()
}

pub async fn releases(id: &str) -> Result<Vec<Release>, ProviderError> {
    let url = watch_url(id)?;
    Ok(parse_releases(&video(id).await?, &url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_videos_become_results() {
        let found = json!({ "entries": [
            { "id": "dQw4w9WgXcQ", "title": "A video", "channel": "Someone" },
            { "id": "UCuAXFkgsw1L7xaCfnd5JJOw", "title": "A channel" },
        ]});
        let items = parse_results(&found);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].year.as_deref(), Some("Someone"));
    }

    #[test]
    fn releases_are_listed_once_per_height_highest_first() {
        let video = json!({ "title": "T", "formats": [
            { "vcodec": "avc1", "width": 640, "height": 360 },
            { "vcodec": "vp9", "width": 1920, "height": 1080 },
            { "vcodec": "avc1", "width": 1920, "height": 1080 },
            { "vcodec": "none", "width": null, "height": null },
        ]});
        let releases = parse_releases(&video, "https://www.youtube.com/watch?v=x");
        let heights: Vec<_> = releases.iter().map(Release::resolution_u64).collect();
        assert_eq!(heights, [1080, 360]);
    }

    #[test]
    fn ids_cannot_smuggle_anything_into_the_command() {
        assert!(watch_url("--exec=calc").is_err());
        assert!(watch_url("a&b").is_err());
        assert!(is_youtube_url(&watch_url("dQw4w9WgXcQ").unwrap()));
    }
}
