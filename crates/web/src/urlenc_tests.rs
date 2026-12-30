//! Unit tests of the URL percent-encoding helpers.

use crate::urlenc::{url_decode, url_encode};

#[test]
fn url_encode_escapes_reserved_and_unicode() {
    assert_eq!(url_encode("a b"), "a%20b");
    assert_eq!(url_encode("a+b/c=d&?e%"), "a%2Bb%2Fc%3Dd%26%3Fe%25");
    // The unreserved characters are kept as-is.
    assert_eq!(url_encode("abc-XYZ0189._~"), "abc-XYZ0189._~");
    // Multibyte characters are escaped byte by byte.
    assert_eq!(url_encode("h\u{00e9}llo"), "h%C3%A9llo");
    assert_eq!(url_encode(""), "");
}

/// A token carrying every character that would break a query string.
const TOKEN: &str = "tok en +/=&?%~end";

#[test]
fn page_token_round_trips_special_characters() {
    let encoded = url_encode(TOKEN);
    // No raw query syntax survives encoding.
    for raw in ['+', '/', '=', '&', '?', ' '] {
        assert!(!encoded.contains(raw), "raw {raw:?} in {encoded}");
    }
    // Every % starts a complete escape with two hex digits.
    let bytes = encoded.as_bytes();
    let mut position = 0;
    while position < bytes.len() {
        if bytes[position] == b'%' {
            assert!(
                position + 2 < bytes.len()
                    && (bytes[position + 1..position + 3])
                        .iter()
                        .all(u8::is_ascii_hexdigit),
                "malformed escape in {encoded}"
            );
            position += 3;
        } else {
            position += 1;
        }
    }
    // Decoding restores the token exactly.
    assert_eq!(url_decode(&encoded), TOKEN);
    // The token also round-trips inside a full query string, as the route
    // would build and receive it.
    let query = format!("page={encoded}");
    let value = query
        .strip_prefix("page=")
        .expect("the parameter name precedes the value");
    assert_eq!(url_decode(value), TOKEN);
}

#[test]
fn url_decode_keeps_invalid_escapes_literally() {
    assert_eq!(url_decode("a%GGc"), "a%GGc");
    assert_eq!(url_decode("50%"), "50%");
    assert_eq!(url_decode("plus+sign"), "plus+sign");
}

#[test]
fn url_decode_restores_multibyte_characters() {
    assert_eq!(url_decode("h%C3%A9llo"), "h\u{00e9}llo");
    let text = "caf\u{00e9} \u{1f98a}";
    assert_eq!(url_decode(&url_encode(text)), text);
    // Raw (unescaped) multibyte characters pass through unchanged.
    assert_eq!(url_decode("h\u{00e9}llo"), "h\u{00e9}llo");
}
