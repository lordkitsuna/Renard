//! The `qhash` query parameter the client must send when a hash secret is set.

use std::collections::BTreeSet;

/// The `qhash` length in hex chars.
pub const QHASH_LEN: usize = 32;

/// The first 32 hex chars (128 bits) of the BLAKE3 hash of a request.
/// Piped uses 8; only Renard signs and checks these URLs, and 8 hex chars
/// (32 bits) could be brute-forced against a public proxy.
///
/// Byte order, as Piped-Backend generates it (URLUtils.java:121-131) and
/// piped-proxy verifies it (main.rs:292-360): the query pairs except `qhash`,
/// `range` and `rewrite`, decoded (form_urlencoded: percent escapes and `+`
/// to space), sorted by (key, value) and deduplicated, each key then its
/// value; then the request path, truncated at a `/range/` marker if present;
/// then the secret.
///
/// Also used by the SABR segment proxy (yt-sabr-3b) to sign its own URLs:
/// the same recipe over its own path and pairs, so "signed like the other
/// proxy URLs" means byte-identical input to the same hash.
pub fn query_hash(pairs: &[(String, String)], path: &str, secret: &str) -> String {
    let set = decoded_pairs(pairs);
    let mut hasher = blake3::Hasher::new();
    for (key, value) in &set {
        hasher.update(key.as_bytes());
        hasher.update(value.as_bytes());
    }
    hasher.update(hash_path(path).as_bytes());
    hasher.update(secret.as_bytes());
    let hash = hasher.finalize().to_hex();
    hash.as_str()[..QHASH_LEN].to_string()
}

/// Whether the `qhash` a client sent equals the expected one. The bytes
/// are compared in constant time, so response timing does not reveal how
/// many leading characters of a guess were right.
#[must_use]
pub fn qhash_matches(given: Option<&str>, expected: &str) -> bool {
    let Some(given) = given else {
        return false;
    };
    if given.len() != expected.len() {
        return false;
    }
    given
        .bytes()
        .zip(expected.bytes())
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

/// The decoded, sorted, deduplicated pairs fed to the hash. The raw pairs
/// are re-joined as `key=value&...` and parsed with `form_urlencoded`, which
/// percent-decodes and turns `+` into a space, matching the decoded pairs
/// Piped-Backend hashes (URLUtils.java:121-131) and piped-proxy verifies
/// (main.rs:292-360); `qhash`, `range` and `rewrite` are skipped.
fn decoded_pairs(pairs: &[(String, String)]) -> BTreeSet<(String, String)> {
    let raw = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let mut set = BTreeSet::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        if !matches!(key.as_ref(), "qhash" | "range" | "rewrite") {
            set.insert((key.into_owned(), value.into_owned()));
        }
    }
    set
}

/// The path bytes fed to the hash: everything up to and including a `/range/`
/// marker if present, otherwise the whole path (piped-proxy main.rs:330-343).
fn hash_path(path: &str) -> &str {
    const MARKER: &str = "/range/";
    match path.find(MARKER) {
        Some(position) => &path[..position + MARKER.len()],
        None => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qhash_matches_only_the_exact_hash() {
        assert!(super::qhash_matches(Some("0a1b2c3d"), "0a1b2c3d"));
        assert!(!super::qhash_matches(Some("0a1b2c3e"), "0a1b2c3d"));
        assert!(!super::qhash_matches(Some("0a1b2c3"), "0a1b2c3d"));
        assert!(!super::qhash_matches(Some(""), "0a1b2c3d"));
        assert!(!super::qhash_matches(None, "0a1b2c3d"));
    }

    fn pairs() -> Vec<(String, String)> {
        vec![
            ("host".to_string(), "googlevideo.com".to_string()),
            ("pl".to_string(), "12".to_string()),
        ]
    }

    #[test]
    fn same_input_same_hash() {
        let pairs = pairs();
        assert_eq!(
            query_hash(&pairs, "/videoplayback", "secret"),
            query_hash(&pairs, "/videoplayback", "secret"),
            "the hash is deterministic"
        );
    }

    #[test]
    fn changing_a_value_changes_the_hash() {
        let base = query_hash(&pairs(), "/videoplayback", "secret");
        let mut changed = pairs();
        changed[1].1 = "13".to_string();
        assert_ne!(
            base,
            query_hash(&changed, "/videoplayback", "secret"),
            "the value is part of the hash"
        );
    }

    #[test]
    fn changing_the_path_changes_the_hash() {
        let base = query_hash(&pairs(), "/videoplayback", "secret");
        assert_ne!(
            base,
            query_hash(&pairs(), "/other", "secret"),
            "the path is part of the hash"
        );
    }

    #[test]
    fn changing_the_secret_changes_the_hash() {
        let base = query_hash(&pairs(), "/videoplayback", "secret");
        assert_ne!(
            base,
            query_hash(&pairs(), "/videoplayback", "other"),
            "the secret is part of the hash"
        );
    }

    #[test]
    fn pair_order_does_not_matter() {
        let mut reversed = pairs();
        reversed.reverse();
        assert_eq!(
            query_hash(&pairs(), "/videoplayback", "secret"),
            query_hash(&reversed, "/videoplayback", "secret"),
            "pairs are sorted before hashing"
        );
    }

    #[test]
    fn excluded_pairs_do_not_matter() {
        let base = query_hash(&pairs(), "/videoplayback", "secret");
        let mut excluded = pairs();
        excluded.push(("qhash".to_string(), "00000000".to_string()));
        excluded.push(("range".to_string(), "0-9".to_string()));
        excluded.push(("rewrite".to_string(), "false".to_string()));
        assert_eq!(
            base,
            query_hash(&excluded, "/videoplayback", "secret"),
            "qhash/range/rewrite are not hashed"
        );
    }

    #[test]
    fn path_truncated_at_range_marker() {
        assert_eq!(
            query_hash(&pairs(), "/videoplayback/abc/range/0-9/file.ts", "secret"),
            query_hash(
                &pairs(),
                "/videoplayback/abc/range/512-1023/file.ts",
                "secret"
            ),
            "only the path up to /range/ is hashed"
        );
    }

    #[test]
    fn returns_thirty_two_hex_chars() {
        let hash = query_hash(&pairs(), "/videoplayback", "secret");
        assert_eq!(hash.len(), 32, "the hash is 32 chars (128 bits) long");
        assert!(
            hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "got {hash}"
        );
    }

    #[test]
    fn percent_escape_decodes_before_hashing() {
        let encoded = vec![("sig".to_string(), "AB%2CCD".to_string())];
        let decoded = vec![("sig".to_string(), "AB,CD".to_string())];
        assert_eq!(
            query_hash(&encoded, "/videoplayback", "secret"),
            query_hash(&decoded, "/videoplayback", "secret"),
            "percent escapes are decoded before hashing"
        );
    }

    #[test]
    fn plus_decodes_to_space() {
        let plus = vec![("a".to_string(), "b+c".to_string())];
        let space = vec![("a".to_string(), "b%20c".to_string())];
        assert_eq!(
            query_hash(&plus, "/videoplayback", "secret"),
            query_hash(&space, "/videoplayback", "secret"),
            "+ decodes to a space"
        );
    }

    #[test]
    fn duplicated_pairs_hash_once() {
        let single = vec![("pl".to_string(), "12".to_string())];
        let doubled = vec![
            ("pl".to_string(), "12".to_string()),
            ("pl".to_string(), "12".to_string()),
        ];
        assert_eq!(
            query_hash(&single, "/videoplayback", "secret"),
            query_hash(&doubled, "/videoplayback", "secret"),
            "duplicate pairs are hashed once"
        );
    }

    // Self-generated vector (not cross-checked with the Java generator).
    // The first 8 chars are the old Piped-length vector: same recipe.
    #[test]
    fn known_vector() {
        let hash = query_hash(&pairs(), "/videoplayback", "secret");
        assert_eq!(hash, "7f6802fadd3342c2584ba30deac6962b", "known vector");
        assert!(hash.starts_with("7f6802fa"), "the Piped-length prefix");
    }
}
