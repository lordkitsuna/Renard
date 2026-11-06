//! SHA-256 hash prefix used for the privacy-preserving lookups.

use sha2::Digest;
use sha2::Sha256;

/// Lowercase hex SHA-256 of `video_id`.
pub fn hash_hex(video_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(video_id.as_bytes());
    hex::encode(hasher.finalize())
}

/// First 4 hex chars of the hash; the only part ever sent to the servers.
pub fn hash_prefix(video_id: &str) -> String {
    let full = hash_hex(video_id);
    full[..4].to_string()
}

#[cfg(test)]
mod tests {
    use super::{hash_hex, hash_prefix};

    #[test]
    fn hash_prefix_is_four_lowercase_hex_chars() {
        let video_id = "dQw4w9WgXcQ";
        let prefix = hash_prefix(video_id);
        assert_eq!(prefix.len(), 4, "prefix is 4 chars");
        assert!(
            prefix
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "prefix {prefix} is lowercase hex"
        );
        assert!(
            hash_hex(video_id).starts_with(&prefix),
            "prefix is the start of the full hash"
        );
    }

    #[test]
    fn hash_hex_is_64_chars() {
        assert_eq!(
            hash_hex("dQw4w9WgXcQ").len(),
            64,
            "full hash is 64 hex chars"
        );
    }
}
