//! JSON contract test for the playlist type.
//!
//! The serialized key set must equal the field names of the Java class it
//! mirrors (reference/Piped-Backend, me/kavin/piped/utils/obj/Playlist).
//! The backend serializes nulls, so a default value carries every key.

use model::playlist::Playlist;

/// Serialized object keys of `value`, sorted.
fn keys<T: serde::Serialize>(value: &T) -> Vec<String> {
    let value = serde_json::to_value(value).expect("serializes");
    let object = value.as_object().expect("is an object");
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort();
    keys
}

/// Java field names from the mirrored class, sorted.
fn expected(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

#[test]
fn playlist_keys() {
    assert_eq!(
        keys(&Playlist::default()),
        expected(&[
            "name",
            "thumbnailUrl",
            "description",
            "bannerUrl",
            "nextpage",
            "uploader",
            "uploaderUrl",
            "uploaderAvatar",
            "videos",
            "relatedStreams",
        ])
    );
}
