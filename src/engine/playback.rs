//! Turns a chosen release into something a player can open.

use std::time::Duration;

use crate::providers::models::{
    PlaybackSource, ProviderError, ProviderKind, Release, ResolutionIntent, SubtitleOption,
};
use crate::service::MovieBoxService;

const RESOLVE_TIMEOUT: Duration = Duration::from_secs(18);
const CAPTIONS_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
pub struct PreparedPlayback {
    pub source: PlaybackSource,
    /// Subtitles the user may pick from. Empty when the provider offers none.
    pub subtitles: Vec<SubtitleOption>,
}

pub struct EpisodeRef<'a> {
    pub subject_id: &'a str,
    pub sibling_ids: &'a [String],
    pub season: usize,
    pub episode: usize,
}

/// The id used for caption lookup: the release's own, else a sibling's.
pub fn caption_resource_id<'a>(release: &'a Release, siblings: &'a [Release]) -> Option<&'a str> {
    release
        .resource_id
        .as_deref()
        .or_else(|| siblings.iter().find_map(|r| r.resource_id.as_deref()))
}

pub async fn prepare(
    service: &MovieBoxService,
    release: &Release,
    siblings: &[Release],
    episode: EpisodeRef<'_>,
) -> Result<PreparedPlayback, ProviderError> {
    let Some(mirror) = release.mirrors.first() else {
        return Err(ProviderError::Unavailable(
            "No playable mirrors were found for this release.".into(),
        ));
    };

    if release.provider == ProviderKind::FourKHdHub {
        let Some(client) = service.fourk_client.as_ref() else {
            return Err(ProviderError::Unavailable(
                "4KHDHub provider is unavailable".into(),
            ));
        };
        let source = tokio::time::timeout(
            RESOLVE_TIMEOUT,
            client.resolve_release(release, ResolutionIntent::Playback),
        )
        .await
        .map_err(|_| ProviderError::Unavailable("4KHDHub: Timed out.".into()))??;
        return Ok(PreparedPlayback {
            source,
            subtitles: Vec::new(),
        });
    }

    let source = PlaybackSource {
        provider: release.provider,
        url: mirror.resolver_url.clone(),
        headers: mirror.headers.clone(),
        subtitle: None,
        source_label: mirror.label.clone(),
        max_height: Some(release.resolution_u64()).filter(|&h| h > 0),
    };

    let mut subtitles = Vec::new();
    if release.provider == ProviderKind::MovieBox
        && let Some(resource_id) = caption_resource_id(release, siblings)
    {
        // Missing captions never block playback.
        match tokio::time::timeout(
            CAPTIONS_TIMEOUT,
            service.get_ext_captions(
                episode.subject_id,
                resource_id,
                episode.sibling_ids,
                episode.season,
                episode.episode,
            ),
        )
        .await
        {
            Ok(Ok(found)) => subtitles = found,
            Ok(Err(err)) => log::warn!("subtitle lookup failed: {err}"),
            Err(_) => log::warn!("subtitle lookup timed out"),
        }
    }

    Ok(PreparedPlayback { source, subtitles })
}

/// mpv sends custom headers itself, so only DASH streams go through the local proxy.
pub fn needs_proxy(source: &PlaybackSource) -> bool {
    crate::player::is_dash_url(&source.url)
}
