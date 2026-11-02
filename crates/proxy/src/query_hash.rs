//! The `qhash` query parameter the client must send when a hash secret is set.

use std::collections::BTreeSet;

/// The first 8 hex chars of the BLAKE3 hash of a request.
///
/// Byte order, as Piped-Backend generates it (URLUtils.java:121-131) and
/// piped-proxy verifies it (main.rs:292-360): the query pairs except `qhash`,
/// `range` and `rewrite`, sorted by (key, value), each key then its value;
/// then the request path, truncated at a `/range/` marker if present; then
/// the secret. Values are the raw, still percent-encoded bytes.
pub(crate) fn query_hash(pairs: &[(String, String)], path: &str, secret: &str) -> String {
    let mut set: BTreeSet<(Vec<u8>, Vec<u8>)> = BTreeSet::new();
    for (key, value) in pairs {
        if !matches!(key.as_str(), "qhash" | "range" | "rewrite") {
            set.insert((key.as_bytes().to_vec(), value.as_bytes().to_vec()));
        }
    }
    let mut hasher = blake3::Hasher::new();
    for (key, value) in &set {
        hasher.update(key);
        hasher.update(value);
    }
    hasher.update(hash_path(path).as_bytes());
    hasher.update(secret.as_bytes());
    let hash = hasher.finalize().to_hex();
    hash.as_str()[..8].to_string()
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
    fn returns_eight_hex_chars() {
        let hash = query_hash(&pairs(), "/videoplayback", "secret");
        assert_eq!(hash.len(), 8, "the hash is 8 chars long");
        assert!(
            hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "got {hash}"
        );
    }

    // Self-generated vector (not cross-checked with the Java generator).
    #[test]
    fn known_vector() {
        let hash = query_hash(&pairs(), "/videoplayback", "secret");
        assert_eq!(hash, "7f6802fa", "known vector");
    }
}
