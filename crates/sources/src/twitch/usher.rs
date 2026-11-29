//! Parsing of usher master playlists: the `#EXT-X-STREAM-INF` variant lineup
//! and the quality labels the picker shows.

use url::Url;

use model::source::LiveVariant;

/// Builds the [`LiveStatus`] for one channel from its GQL user (and stream).
/// The user agent the usher playlist fetches send: twitch serves the web
/// variant lineup to browser agents.
pub(super) const USHER_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0";

/// Parses the `#EXT-X-STREAM-INF` variants of a live master playlist. The
/// URL line following a `#EXT-X-STREAM-INF` line is the variant; relative
/// URLs resolve against `base`, unresolvable lines are skipped.
pub(super) fn parse_master(text: &str, base: &str) -> Vec<LiveVariant> {
    let Ok(base) = Url::parse(base) else {
        return Vec::new();
    };
    let mut variants: Vec<LiveVariant> = Vec::new();
    let mut pending: Option<LiveVariant> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(attributes) = trimmed.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(master_variant(attributes));
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(mut variant) = pending.take() else {
            continue;
        };
        let Ok(resolved) = base.join(trimmed) else {
            continue;
        };
        variant.url = resolved.to_string();
        variant.label = variant_label(&resolved, &variant, variants.len() + 1);
        variants.push(variant);
    }
    variants
}

/// The variant fields stated by a `#EXT-X-STREAM-INF` attribute list.
pub(super) fn master_variant(attributes: &str) -> LiveVariant {
    let mut variant = LiveVariant::default();
    for (key, value) in stream_inf_attributes(attributes) {
        match key.as_str() {
            "BANDWIDTH" => variant.bandwidth = value.parse().unwrap_or(0),
            "FRAME-RATE" => variant.frame_rate = value.parse().unwrap_or(0.0),
            "RESOLUTION" => {
                let (width, height) = value.split_once('x').unwrap_or(("0", "0"));
                variant.width = width.parse().unwrap_or(0);
                variant.height = height.parse().unwrap_or(0);
            }
            _ => {}
        }
    }
    variant.audio_only = variant.height == 0;
    variant
}

/// Splits a `#EXT-X-STREAM-INF` attribute list on commas that are outside
/// quoted values, upper-casing the keys and unquoting the values.
fn stream_inf_attributes(attributes: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in attributes.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(attribute_pair(&current));
                current.clear();
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        out.push(attribute_pair(&current));
    }
    out.into_iter().filter(|(key, _)| !key.is_empty()).collect()
}

/// Splits one `KEY=VALUE` attribute.
fn attribute_pair(pair: &str) -> (String, String) {
    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
    (
        key.trim().to_ascii_uppercase(),
        value.trim().trim_matches('"').to_owned(),
    )
}

/// The selector label for a variant: the `quality` query param of the
/// usher URL ("1080p60", "audio_only"), else "audio" for audio-only
/// variants, else "v{n}" by position.
fn variant_label(url: &Url, variant: &LiveVariant, position: usize) -> String {
    let quality = url
        .query_pairs()
        .find(|(key, _)| key == "quality")
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let sanitized: String = quality
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    if !sanitized.is_empty() {
        return sanitized;
    }
    if variant.audio_only {
        "audio".to_owned()
    } else {
        format!("v{position}")
    }
}
