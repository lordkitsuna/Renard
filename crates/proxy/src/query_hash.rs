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

/// [`query_hash`] for many paths that share their query pairs and the
/// start of their path (decisions-f2: a long video's SABR manifest signs
/// some 30,000 segment URLs at once). The pairs are decoded, sorted and
/// joined with the path prefix once; each URL then hashes those bytes,
/// its own path tail and the secret, with no allocation. (Cloning a
/// hasher fed with them instead copies its whole state, about 1.9 KB,
/// to save hashing some 50 bytes: no faster in a debug build, 2026-12-30.)
/// The result is byte-identical to [`query_hash`] over the same pairs and
/// the whole path. Holds the secret: never log it.
pub struct PrefixedQueryHash {
    /// The hash input before the path tail: the pairs, then the prefix.
    shared_input: Vec<u8>,
    /// The inputs, for the rare path that [`hash_path`] would truncate.
    pairs: Vec<(String, String)>,
    path_prefix: String,
    secret: String,
    /// The prefix itself holds a `/range/` marker: the hash ignores
    /// every tail, so it is one value.
    constant: Option<String>,
}

impl PrefixedQueryHash {
    /// The hashes for `pairs` and paths starting with `path_prefix`.
    #[must_use]
    pub fn new(pairs: &[(String, String)], path_prefix: &str, secret: &str) -> Self {
        let constant = path_prefix
            .contains(RANGE_MARKER)
            .then(|| query_hash(pairs, path_prefix, secret));
        let mut shared_input = Vec::new();
        for (key, value) in &decoded_pairs(pairs) {
            shared_input.extend_from_slice(key.as_bytes());
            shared_input.extend_from_slice(value.as_bytes());
        }
        shared_input.extend_from_slice(path_prefix.as_bytes());
        Self {
            shared_input,
            pairs: pairs.to_vec(),
            path_prefix: path_prefix.to_owned(),
            secret: secret.to_owned(),
            constant,
        }
    }

    /// Appends the `qhash` of the path `path_prefix` + `tail` to `out`
    /// ([`QHASH_LEN`] hex chars), the same as [`query_hash`] gives.
    pub fn push_hash(&self, tail: &str, out: &mut String) {
        if let Some(constant) = &self.constant {
            out.push_str(constant);
            return;
        }
        if marker_reaches_into(&self.path_prefix, tail) {
            let path = format!("{}{tail}", self.path_prefix);
            out.push_str(&query_hash(&self.pairs, &path, &self.secret));
            return;
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(&self.shared_input);
        hasher.update(tail.as_bytes());
        hasher.update(self.secret.as_bytes());
        out.push_str(&hasher.finalize().to_hex().as_str()[..QHASH_LEN]);
    }
}

/// Whether `prefix` + `tail` holds a `/range/` marker that `prefix` alone
/// does not: one inside `tail`, or one starting in `prefix` and ending in
/// `tail`.
fn marker_reaches_into(prefix: &str, tail: &str) -> bool {
    if tail.contains(RANGE_MARKER) {
        return true;
    }
    (1..RANGE_MARKER.len()).any(|split| {
        let (head, rest) = RANGE_MARKER.split_at(split);
        prefix.ends_with(head) && tail.starts_with(rest)
    })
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
    match path.find(RANGE_MARKER) {
        Some(position) => &path[..position + RANGE_MARKER.len()],
        None => path,
    }
}

/// The path marker [`hash_path`] truncates after.
const RANGE_MARKER: &str = "/range/";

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

    fn prefixed(prefix: &str, tail: &str) -> String {
        let mut out = String::new();
        PrefixedQueryHash::new(&pairs(), prefix, "secret").push_hash(tail, &mut out);
        out
    }

    #[test]
    fn prefixed_hash_equals_the_whole_path_hash() {
        for (prefix, tail) in [
            ("/proxy/sabr/sid/", "137_1700/init"),
            ("/proxy/sabr/sid/", "137_1700/42"),
            ("", "/videoplayback"),
            ("/videoplayback", ""),
            // A marker inside the tail, across the split, in the prefix.
            ("/proxy/", "a/range/0-9/file.ts"),
            ("/proxy/a/ran", "ge/0-9/file.ts"),
            ("/proxy/a/", "range/0-9/file.ts"),
            ("/proxy/a", "/range/0-9"),
            ("/proxy/a/range/", "512-1023/file.ts"),
            ("/proxy/a/range/0", "-9/file.ts"),
            ("/proxy/\u{e4}/", "r\u{e4}nge/1"),
        ] {
            assert_eq!(
                prefixed(prefix, tail),
                query_hash(&pairs(), &format!("{prefix}{tail}"), "secret"),
                "prefix {prefix:?}, tail {tail:?}"
            );
        }
    }

    #[test]
    fn prefixed_hash_appends_to_what_is_there() {
        let mut out = String::from("qhash=");
        PrefixedQueryHash::new(&pairs(), "/video", "secret").push_hash("playback", &mut out);
        assert_eq!(
            out,
            format!("qhash={}", query_hash(&pairs(), "/videoplayback", "secret")),
            "appended after the existing text"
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
