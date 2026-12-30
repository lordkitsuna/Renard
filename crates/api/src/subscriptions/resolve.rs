//! Lazy channel-metadata resolution for stored subscription rows: a row without
//! a name is resolved through the cached extractor and persisted on success.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use extractor::Extractor;

use crate::subscriptions::types::SubscriptionResponse;

const RESOLVE_CONCURRENCY: usize = 4;
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(3);

/// The metadata snapshot of a channel fetched for a subscription row.
pub(crate) struct ResolvedChannel {
    pub(crate) name: String,
    pub(crate) avatar_url: Option<String>,
    pub(crate) verified: bool,
}

/// The metadata of one channel; a failed or timed-out fetch is `None`.
async fn resolve_channel<E>(extractor: &Arc<E>, channel_id: &str) -> Option<ResolvedChannel>
where
    E: Extractor,
{
    let fetched = tokio::time::timeout(RESOLVE_TIMEOUT, extractor.channel(channel_id))
        .await
        .ok()?
        .ok()?;
    Some(ResolvedChannel {
        name: fetched.name.unwrap_or_else(|| channel_id.to_string()),
        avatar_url: fetched.avatar_url,
        verified: fetched.verified,
    })
}

/// The metadata of the given channels, resolved with at most
/// `RESOLVE_CONCURRENCY` fetches in flight; a failure is simply absent.
pub(crate) async fn resolve_channels<E>(
    extractor: &Arc<E>,
    channel_ids: &[String],
) -> HashMap<String, ResolvedChannel>
where
    E: Extractor + Send + Sync + 'static,
{
    let permits = Arc::new(tokio::sync::Semaphore::new(RESOLVE_CONCURRENCY));
    let mut tasks = Vec::with_capacity(channel_ids.len());
    for channel_id in channel_ids {
        let extractor = Arc::clone(extractor);
        let permits = Arc::clone(&permits);
        let channel_id = channel_id.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = permits
                .acquire_owned()
                .await
                .expect("the semaphore is never closed");
            let resolved = resolve_channel(&extractor, &channel_id).await;
            (channel_id, resolved)
        }));
    }
    let mut resolved = HashMap::new();
    for task in tasks {
        if let Ok((channel_id, Some(meta))) = task.await {
            resolved.insert(channel_id, meta);
        }
    }
    resolved
}

/// The response items of the given rows, sorted case-insensitively by
/// display name; an unresolved row falls back to the channel id.
pub(crate) fn build_subscription_items(
    rows: &[db::Subscription],
    resolved: &HashMap<String, ResolvedChannel>,
) -> Vec<SubscriptionResponse> {
    let mut items: Vec<(String, SubscriptionResponse)> = rows
        .iter()
        .map(|row| {
            let meta = resolved.get(&row.channel_id);
            let name = row
                .name
                .clone()
                .or_else(|| meta.map(|meta| meta.name.clone()))
                .unwrap_or_else(|| row.channel_id.clone());
            let avatar = row
                .avatar_url
                .clone()
                .or_else(|| meta.and_then(|meta| meta.avatar_url.clone()));
            let verified = row.verified || meta.is_some_and(|meta| meta.verified);
            let item = SubscriptionResponse {
                url: format!("/channel/{}", row.channel_id),
                name: name.clone(),
                avatar,
                verified,
            };
            (name, item)
        })
        .collect();
    items.sort_by_cached_key(|(left, _)| left.to_lowercase());
    items.into_iter().map(|(_, item)| item).collect()
}
