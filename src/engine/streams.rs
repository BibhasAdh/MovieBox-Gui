//! Episode stream lookup: cache, per-provider dispatch, merge and sort.

use crate::providers::ReleaseProvider;
use crate::providers::addons::models::InstalledAddon;
use crate::providers::models::{ProviderError, ProviderKind, Release};
use crate::service::MovieBoxService;

#[derive(Debug, Clone, Default)]
pub struct EpisodeStreams {
    pub releases: Vec<Release>,
    /// Addons whose torrent-only streams were dropped.
    pub blocked_addons: Vec<String>,
}

pub struct StreamQuery<'a> {
    pub provider: ProviderKind,
    pub subject_id: &'a str,
    pub season: usize,
    pub episode: usize,
    pub is_series: bool,
    pub force_refresh: bool,
}

pub async fn episode_streams(
    service: &MovieBoxService,
    addons: &[InstalledAddon],
    query: StreamQuery<'_>,
) -> Result<EpisodeStreams, ProviderError> {
    let StreamQuery {
        provider,
        subject_id,
        season,
        episode,
        is_series,
        force_refresh,
    } = query;

    if !force_refresh {
        let id = subject_id.to_string();
        let cached = tokio::task::spawn_blocking(move || {
            crate::cache::get_provider_stream_cache_typed(provider, &id, season, episode)
        })
        .await;
        if let Ok(Some(releases)) = cached {
            return Ok(EpisodeStreams {
                releases: merge_releases(provider, releases, season, episode),
                blocked_addons: Vec::new(),
            });
        }
    }

    let mut blocked_addons = Vec::new();
    let raw = match provider {
        ProviderKind::Addons => {
            if !addons.iter().any(|a| a.enabled && a.provides_stream) {
                return Err(ProviderError::Unavailable(
                    "No stream addons enabled. Install one from the Addons page.".into(),
                ));
            }
            let (releases, blocked) = crate::providers::addons::aggregate_streams(
                &service.addon_client,
                addons,
                subject_id,
                season,
                episode,
                is_series,
            )
            .await;
            blocked_addons = blocked;
            releases
        }
        ProviderKind::FourKHdHub => match service.fourk_client.as_ref() {
            Some(client) => client.episode_streams(subject_id, season, episode).await?,
            None => {
                return Err(ProviderError::Unavailable(
                    "4KHDHub provider is unavailable".into(),
                ));
            }
        },
        ProviderKind::YouTube => crate::providers::youtube::releases(subject_id).await?,
        ProviderKind::Dramachi => {
            service
                .dramachi_client
                .episode_streams(subject_id, season, episode)
                .await?
        }
        ProviderKind::BdixCircleFtp => {
            service
                .circleftp_client
                .episode_streams(subject_id, season, episode)
                .await?
        }
        ProviderKind::BdixDhakaFlix => {
            service
                .dhakaflix_client
                .episode_streams(subject_id, season, episode)
                .await?
        }
        _ => {
            service
                .client
                .episode_streams(subject_id, season, episode)
                .await?
        }
    };

    let releases = merge_releases(provider, raw, season, episode);
    if !releases.is_empty() {
        let id = subject_id.to_string();
        let to_cache = releases.clone();
        tokio::task::spawn_blocking(move || {
            crate::cache::set_provider_stream_cache_typed(
                provider, &id, season, episode, &to_cache,
            );
        });
    }
    Ok(EpisodeStreams {
        releases,
        blocked_addons,
    })
}

/// Keeps the releases of the requested episode, drops duplicates and sorts by
/// resolution, highest first.
pub fn merge_releases(
    provider: ProviderKind,
    raw: Vec<Release>,
    season: usize,
    episode: usize,
) -> Vec<Release> {
    let mut merged: Vec<Release> = Vec::new();
    for mut item in raw {
        let mut se = item.season.unwrap_or(0);
        let mut ep = item.episode.unwrap_or(0);
        if (season == 0 && episode == 0) || (se == 0 && ep == 0) {
            se = season;
            ep = episode;
        }
        if (se, ep) != (season, episode) {
            continue;
        }
        item.season = Some(se);
        item.episode = Some(ep);

        let link = item.direct_url().unwrap_or("").to_string();
        let duplicate = merged.iter_mut().find(|existing| {
            let other = existing.direct_url().unwrap_or("");
            let same_url = if provider == ProviderKind::YouTube {
                // Every quality shares the watch page.
                false
            } else if provider == ProviderKind::MovieBox {
                let base = link.split('?').next().unwrap_or("");
                !base.is_empty()
                    && base == other.split('?').next().unwrap_or("")
                    && item.quality == existing.quality
            } else {
                !link.is_empty() && link == other
            };
            same_url || (!item.filename.is_empty() && item.filename == existing.filename)
        });
        match duplicate {
            Some(existing) => {
                if existing.mirrors.is_empty() && !item.mirrors.is_empty() {
                    existing.mirrors = item.mirrors;
                }
            }
            None => merged.push(item),
        }
    }
    merged.sort_by_key(|r| std::cmp::Reverse(r.resolution_u64()));
    merged
}
