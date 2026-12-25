use super::*;

/// The versions come from rustypipe's cache layout
/// (`clients.<type>.data.version`), on read and on write; a write
/// without a version keeps the one already noted.
#[test]
fn versions_are_noted_from_the_cache() {
    let dir = std::env::temp_dir().join(format!("renard-versions-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(
        dir.join(CACHE_FILE),
        r#"{"clients":{"desktop":{"data":{"version":"2.20261222.00.00"}}}}"#,
    )
    .expect("cache file");
    let versions = ClientVersions::default();
    let storage = versions.storage(&dir);
    assert_eq!(versions.get(SabrPlayerClient::Desktop), None);
    assert!(storage.read().is_some(), "the cache file reads");
    assert_eq!(
        versions.get(SabrPlayerClient::Desktop).as_deref(),
        Some("2.20261222.00.00")
    );
    assert_eq!(versions.get(SabrPlayerClient::Mweb), None);
    storage.write(r#"{"clients":{"mobile":{"data":{"version":"2.20261223.01.00"}}}}"#);
    assert_eq!(
        versions.get(SabrPlayerClient::Mweb).as_deref(),
        Some("2.20261223.01.00")
    );
    assert_eq!(
        versions.get(SabrPlayerClient::Desktop).as_deref(),
        Some("2.20261222.00.00"),
        "a write without the desktop version keeps it"
    );
    assert_eq!(versions.get(SabrPlayerClient::Ios), None);
    let _ = std::fs::remove_dir_all(&dir);
}
