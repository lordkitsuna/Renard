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

#[test]
fn htmx_asset_has_known_hash_and_licence_sidecar_exists() {
    let hash = crate::assets::htmx_hash();
    assert_eq!(hash, "e209dda5c8235479", "known htmx 2.0.4 digest prefix");
    assert!(!crate::assets::HTMX.trim().is_empty(), "non-empty");
    assert!(crate::assets::HTMX.contains("htmx"), "htmx source present");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/HTMX.txt");
    let sidecar =
        std::fs::read_to_string(path).expect("the HTMX.txt sidecar next to the vendored file");
    assert!(sidecar.contains("2.0.4"), "version: {sidecar}");
    assert!(
        sidecar.contains("e209dda5c8235479f3166defc7750e1dbcd5a5c1808b7792fc2e6733768fb447"),
        "sha256: {sidecar}"
    );
    let lower = sidecar.to_lowercase();
    assert!(
        lower.contains("0bsd") || lower.contains("zero-clause"),
        "licence: {sidecar}"
    );
}

#[test]
fn player_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::player_hash();
    let second = crate::assets::player_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::PLAYER);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn player_asset_has_no_dynamic_html_or_eval() {
    let js = crate::assets::PLAYER;
    for forbidden in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function",
    ] {
        assert!(
            !js.contains(forbidden),
            "the player island must not build HTML strings or evaluate code ({forbidden})"
        );
    }
}

#[test]
fn player_asset_uses_strict_mode_and_iife() {
    let js = crate::assets::PLAYER;
    assert!(
        js.contains("\"use strict\""),
        "the island must run in strict mode"
    );
    assert!(
        js.contains("(function () {") && js.trim_end().ends_with("}());"),
        "the island must be a self-invoked function so it never leaks globals"
    );
}
