//! Cache-wrapped search, details and homepage requests.

use std::collections::HashMap;

use crate::models::BrowseMetrics;
use crate::providers::models::{CatalogItem, MediaDetails, ProviderError, ProviderKind};
use crate::service::MovieBoxService;

pub async fn search(
    service: &MovieBoxService,
    provider: ProviderKind,
    query: &str,
    page: usize,
    force_refresh: bool,
) -> Result<Vec<CatalogItem>, ProviderError> {
    if !force_refresh {
        let q = query.to_string();
        let cached = tokio::task::spawn_blocking(move || {
            crate::cache::get_provider_search_cache_typed(provider, &q, page)
        })
        .await;
        if let Ok(Some(items)) = cached {
            return Ok(unique_results(provider, items));
        }
    }
    let items = service.search_typed(provider, query, page).await?;
    let q = query.to_string();
    let to_cache = items.clone();
    tokio::task::spawn_blocking(move || {
        crate::cache::set_provider_search_cache_typed(provider, &q, page, &to_cache);
    });
    Ok(unique_results(provider, items))
}

/// Every result must have its own id. MovieBox repeats one for each season of a
/// show, and lists dubbed copies separately.
fn unique_results(provider: ProviderKind, items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    if provider == ProviderKind::MovieBox {
        return dedupe_items(items);
    }
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.id.value.clone()))
        .collect()
}

pub async fn details(
    service: &MovieBoxService,
    provider: ProviderKind,
    id: &str,
    force_refresh: bool,
) -> Result<MediaDetails, ProviderError> {
    if !force_refresh {
        let key = id.to_string();
        let cached = tokio::task::spawn_blocking(move || {
            crate::cache::get_provider_details_cache_typed(provider, &key)
        })
        .await;
        if let Ok(Some(details)) = cached {
            return Ok(details);
        }
    }
    let details = service.details_typed(provider, id).await?;
    let key = id.to_string();
    let to_cache = details.clone();
    tokio::task::spawn_blocking(move || {
        crate::cache::set_provider_details_cache_typed(provider, &key, &to_cache);
    });
    Ok(details)
}

pub async fn homepage(
    service: &MovieBoxService,
    tab_id: &str,
    page: usize,
) -> Result<(Vec<CatalogItem>, HashMap<String, BrowseMetrics>), String> {
    let tab = tab_id.to_string();
    let cached =
        tokio::task::spawn_blocking(move || crate::cache::get_homepage_cache_typed(&tab, page))
            .await;
    let (items, metrics) = match cached {
        Ok(Some(hit)) => hit,
        _ => {
            let fresh = service.homepage(tab_id, page).await?;
            let tab = tab_id.to_string();
            let to_cache = fresh.clone();
            tokio::task::spawn_blocking(move || {
                crate::cache::set_homepage_cache_typed(&tab, page, &to_cache);
            });
            fresh
        }
    };
    Ok((dedupe_items(items), metrics))
}

/// Cleans titles and drops the repeated and dubbed copies that browse feeds return.
pub fn dedupe_items(items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut out: Vec<CatalogItem> = Vec::with_capacity(items.len());
    for mut item in items {
        if item.id.value.is_empty() {
            continue;
        }
        let raw = item.title.to_lowercase();
        let is_dub = ["[hindi]", "[tamil]", "[telugu]", "[english]"]
            .iter()
            .any(|tag| raw.contains(tag));
        item.title = crate::providers::moviebox::clean_moviebox_title(&item.title).to_string();
        let duplicate = out.iter().any(|other| {
            other.id.value == item.id.value
                || (other.title == item.title
                    && other.media_type == item.media_type
                    && (is_dub || other.year == item.year))
        });
        if !duplicate {
            out.push(item);
        }
    }
    out
}
