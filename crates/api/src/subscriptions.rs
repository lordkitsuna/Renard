//! The subscription routes: subscribe, unsubscribe, the subscribed check,
//! the list (with lazy channel metadata), the import and the
//! unauthenticated list variant.
//!
//! The metadata of a stored channel is a lazy snapshot: rows without a
//! name are resolved through the cached extractor (at most
//! `RESOLVE_CONCURRENCY` fetches at a time, `RESOLVE_TIMEOUT` each) and a
//! successful fetch is persisted. A failed fetch shows the channel id as
//! the name for that response only.

mod handlers;
mod html;
mod resolve;
mod types;

pub(crate) use handlers::{
    import, subscribe, subscribed, subscriptions, unauthenticated_get, unauthenticated_post,
    unsubscribe,
};
pub use html::{
    SubscriptionRow, is_subscribed, list_user_subscriptions, subscribe_user, unsubscribe_user,
};
pub(crate) use types::is_valid_channel_id;

#[cfg(test)]
pub(crate) use types::{channel_id_from_body, channel_ids_from_body};

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod tests;
