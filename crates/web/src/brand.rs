//! The Renard brand: its name and its mark (rebrand-1).
//!
//! The mark is a fox head in profile that doubles as a play button, in the
//! Ember gradient on a dark rounded square (the Foxden family's
//! construction). It is shown inline in the site header and, as a `data:`
//! URI, as the favicon: no extra route, and the CSP already allows `data:`
//! images.

/// The product name as people read it.
pub const NAME: &str = "Renard";

/// The mark, 64×64 SVG.
pub const MARK_SVG: &str = include_str!("../assets/renard-mark.svg");

/// The page's `theme-color` (the Ember page background).
pub const THEME_COLOR: &str = "#120e0b";

/// The mark as a `data:` URI for `<link rel="icon">`.
pub fn favicon_href() -> String {
    let mut href = String::from("data:image/svg+xml,");
    for c in MARK_SVG.trim().chars() {
        match c {
            '#' => href.push_str("%23"),
            '%' => href.push_str("%25"),
            '"' => href.push('\''),
            '<' => href.push_str("%3C"),
            '>' => href.push_str("%3E"),
            '\n' | '\r' => {}
            other => href.push(other),
        }
    }
    href
}
