//! The brand constants (rebrand-1).

use super::brand::{MARK_SVG, NAME, favicon_href};

#[test]
fn the_favicon_is_an_escaped_svg_data_uri() {
    let href = favicon_href();
    assert!(href.starts_with("data:image/svg+xml,%3Csvg "), "{href}");
    assert!(href.contains("%23f2762e"), "the gradient survives: {href}");
    for raw in ['#', '<', '>', '"', '\n'] {
        assert!(
            !href.contains(raw),
            "{raw:?} is escaped in the data URI: {href}"
        );
    }
}

#[test]
fn the_mark_is_one_svg_named_after_the_product() {
    assert!(MARK_SVG.trim_start().starts_with("<svg "));
    assert!(MARK_SVG.trim_end().ends_with("</svg>"));
    assert!(MARK_SVG.contains(&format!("aria-label=\"{NAME}\"")));
}
