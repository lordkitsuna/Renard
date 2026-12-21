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

#[test]
fn player_sb_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::player_sb_hash();
    let second = crate::assets::player_sb_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::PLAYER_SB);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn player_sb_asset_has_no_dynamic_html_or_eval() {
    let js = crate::assets::PLAYER_SB;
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
            "the island must not build HTML strings or evaluate code ({forbidden})"
        );
    }
}

#[test]
fn player_sb_asset_uses_strict_mode_and_iife() {
    let js = crate::assets::PLAYER_SB;
    assert!(
        js.contains("\"use strict\""),
        "the island must run in strict mode"
    );
    assert!(
        js.contains("(function () {") && js.trim_end().ends_with("}());"),
        "the island must be a self-invoked function so it never leaks globals"
    );
}

#[test]
fn player_mini_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::player_mini_hash();
    let second = crate::assets::player_mini_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::PLAYER_MINI);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn player_mini_asset_has_no_dynamic_html_or_eval() {
    let js = crate::assets::PLAYER_MINI;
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
            "the island must not build HTML strings or evaluate code ({forbidden})"
        );
    }
}

#[test]
fn player_mini_asset_uses_strict_mode_and_iife() {
    let js = crate::assets::PLAYER_MINI;
    assert!(
        js.contains("\"use strict\""),
        "the island must run in strict mode"
    );
    assert!(
        js.contains("(function () {") && js.trim_end().ends_with("}());"),
        "the island must be a self-invoked function so it never leaks globals"
    );
}

#[test]
fn player_history_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::player_history_hash();
    let second = crate::assets::player_history_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::PLAYER_HISTORY);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn player_history_asset_has_no_dynamic_html_or_eval() {
    let js = crate::assets::PLAYER_HISTORY;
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
            "the island must not build HTML strings or evaluate code ({forbidden})"
        );
    }
}

#[test]
fn player_history_asset_uses_strict_mode_and_iife() {
    let js = crate::assets::PLAYER_HISTORY;
    assert!(
        js.contains("\"use strict\""),
        "the island must run in strict mode"
    );
    assert!(
        js.contains("(function () {") && js.trim_end().ends_with("}());"),
        "the island must be a self-invoked function so it never leaks globals"
    );
}

#[test]
fn ui_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::ui_hash();
    let second = crate::assets::ui_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::UI);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn ui_asset_has_no_dynamic_html_or_eval() {
    let js = crate::assets::UI;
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
            "the loader must not build HTML strings or evaluate code ({forbidden})"
        );
    }
}

#[test]
fn ui_asset_uses_strict_mode_and_iife() {
    let js = crate::assets::UI;
    assert!(
        js.contains("\"use strict\""),
        "the loader must run in strict mode"
    );
    assert!(
        js.contains("(function () {") && js.trim_end().ends_with("}());"),
        "the loader must be a self-invoked function so it never leaks globals"
    );
}

#[test]
fn player_asset_has_sponsorblock_section_and_known_categories_only() {
    let js = crate::assets::PLAYER_SB;
    assert!(
        js.contains("--- SponsorBlock + chapters ---"),
        "the island owns the SponsorBlock + chapters section"
    );
    for category in [
        "sponsor",
        "selfpromo",
        "interaction",
        "intro",
        "outro",
        "preview",
        "music_offtopic",
        "filler",
    ] {
        assert!(
            js.contains(category),
            "the island must know the {category} category"
        );
    }
    for other in ["poi_highlight", "full_podcast", "sensitive", "donation"] {
        let class = format!("seg-{other}");
        assert!(
            !js.contains(&class),
            "unknown segment classes must not be built ({class})"
        );
    }
}

#[test]
fn sponsorblock_settings_use_readable_names_and_a_legend() {
    let js = crate::assets::PLAYER_SB;
    for name in [
        "\"Sponsor\"",
        "\"Self-promotion\"",
        "\"Like and subscribe\"",
        "\"Non-music part\"",
        "\"Filler\"",
    ] {
        assert!(js.contains(name), "missing the readable name {name}");
    }
    assert!(
        js.contains("player-sb-legend"),
        "a legend names the bar colours"
    );
    assert!(
        !js.contains("row.textContent = category"),
        "the raw category key is never the row label"
    );
}

#[test]
fn shaka_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::shaka_hash();
    let second = crate::assets::shaka_hash();
    assert_eq!(first, second, "stable across calls");
    assert_eq!(first.len(), 16, "16 hex chars: {first}");
    assert!(first.bytes().all(|b| b.is_ascii_hexdigit()), "hex: {first}");
    let digest = auth::hash_token(crate::assets::SHAKA);
    let expected = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first, &expected, "first 16 hex of sha256");
}

#[test]
fn shaka_sidecar_and_licence_exist_and_name_version() {
    let sidecar = include_str!("../assets/SHAKA.txt");
    let licence = include_str!("../assets/SHAKA-LICENSE.txt");
    let lower = sidecar.to_lowercase();
    assert!(
        lower.contains("shaka-player 5.3.4"),
        "the sidecar names the package and version"
    );
    assert!(
        lower.contains("76e6481647db316c197e13bdd7e344f16dd568871e07b46c8f5f4346c582758c"),
        "the sidecar records the sha256 of the vendored file"
    );
    assert!(
        lower.contains("apache"),
        "the sidecar names the Apache-2.0 licence: {sidecar}"
    );
    assert!(
        !licence.trim().is_empty() && licence.to_lowercase().contains("apache license"),
        "the Apache-2.0 licence text is vendored"
    );
}

#[test]
fn shaka_asset_has_no_eval() {
    let js = crate::assets::SHAKA;
    for forbidden in ["eval(", "new Function"] {
        assert!(
            !js.contains(forbidden),
            "the vendored player must not evaluate strings ({forbidden})"
        );
    }
}

#[test]
fn player_asset_exposes_current_video_and_id() {
    let js = crate::assets::PLAYER;
    assert!(
        js.contains("currentVideo: function"),
        "the island exposes currentVideo so the app shell can read the playing video"
    );
    assert!(
        js.contains("videoId: function"),
        "the island exposes videoId so the app shell can compare watch pages"
    );
}

#[test]
fn player_mini_asset_exposes_to_mini_and_from_mini() {
    let js = crate::assets::PLAYER_MINI;
    assert!(
        js.contains("window.rpPlayer.toMini = toMini"),
        "the island registers toMini on window.rpPlayer"
    );
    assert!(
        js.contains("window.rpPlayer.fromMini = fromMini"),
        "the island registers fromMini on window.rpPlayer"
    );
    assert!(
        js.contains("window.rpMiniPlayer"),
        "the island exposes the mini hook the player teardown calls"
    );
}

#[test]
fn ui_asset_moves_to_mini_on_before_swap() {
    let js = crate::assets::UI;
    assert!(
        js.contains("htmx:beforeSwap"),
        "the app shell listens for htmx:beforeSwap"
    );
    assert!(
        js.contains("player.toMini(miniEl)"),
        "the app shell moves the playing video into the mini-player"
    );
    assert!(
        js.contains("player.fromMini(slot)"),
        "the app shell restores the video from the mini-player"
    );
}

#[test]
fn ui_asset_loads_each_player_script_in_order() {
    let js = crate::assets::UI;
    assert!(
        js.contains("function chainLoad(chain, url)"),
        "each url is captured in its own deferred callback"
    );
    assert!(
        js.contains("chain = chainLoad(chain, url)"),
        "the loop chains every script instead of only the last"
    );
}

#[test]
fn player_accepts_function_shaka_polyfill() {
    let js = crate::assets::PLAYER;
    assert!(
        js.contains("typeof shaka.polyfill === \"function\""),
        "the vendored Shaka exposes polyfill as a factory function, and the ready check must accept it"
    );
}

#[test]
fn player_extras_asset_hash_is_stable_and_16_hex() {
    let first = crate::assets::player_extras_hash();
    assert_eq!(first, crate::assets::player_extras_hash());
    assert_eq!(first.len(), 16);
    assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
}
