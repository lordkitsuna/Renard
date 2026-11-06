//! JSON contract tests for the channel types.
//!
//! Serialized key sets must equal the field names of the Java classes they
//! mirror (reference/Piped-Backend, me/kavin/piped/utils/obj/). The backend
//! serializes nulls, so a default value carries every key.

use model::channel::{Channel, ChannelTab, ChannelTabPage, StreamsPage};

/// Serialized object keys of `value`, sorted.
fn keys<T: serde::Serialize>(value: &T) -> Vec<String> {
    let value = serde_json::to_value(value).expect("serializes");
    let object = value.as_object().expect("is an object");
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort();
    keys
}

/// Java field names from the mirrored classes, sorted.
fn expected(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

#[test]
fn channel_keys() {
    assert_eq!(
        keys(&Channel::default()),
        expected(&[
            "id",
            "name",
            "avatarUrl",
            "bannerUrl",
            "description",
            "nextpage",
            "subscriberCount",
            "verified",
            "relatedStreams",
            "tabs",
        ])
    );
}

#[test]
fn channel_tab_keys() {
    assert_eq!(keys(&ChannelTab::default()), expected(&["name", "data"]));
}

#[test]
fn channel_page_keys() {
    assert_eq!(
        keys(&StreamsPage::default()),
        expected(&["nextpage", "relatedStreams"])
    );
}

#[test]
fn channel_tab_page_keys() {
    assert_eq!(
        keys(&ChannelTabPage::default()),
        expected(&["nextpage", "content"])
    );
}
