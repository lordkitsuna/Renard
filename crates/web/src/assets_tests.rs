//! Unit tests of the embedded stylesheet.

#[test]
fn css_hash_is_stable_and_16_hex() {
    let first = crate::assets::css_hash();
    let second = crate::assets::css_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::CSS);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn css_asset_is_non_empty_and_has_no_external_urls() {
    let css = crate::assets::CSS;
    assert!(!css.trim().is_empty(), "non-empty");
    assert!(!css.contains("http://"), "no http url");
    assert!(!css.contains("https://"), "no https url");
    assert!(!css.contains("@import"), "no @import");
    assert!(!css.contains("url("), "no url()");
}
