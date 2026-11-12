//! Percent-encoding and decoding of query string values.
//!
//! Used to place the extractor's opaque next-page tokens into URLs without
//! letting their characters be interpreted as query syntax.

/// The RFC 3986 unreserved characters, kept as-is by [`url_encode`].
fn is_unreserved(byte: u8) -> bool {
    matches!(
        byte,
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
    )
}

/// Encodes `value` for use in a query string: every byte that is not an
/// unreserved character (spaces, `+`, `/`, `=`, `&`, `?`, `%`, Unicode) is
/// replaced by a `%XX` escape.
pub fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        if is_unreserved(byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Decodes a percent-encoded query value; `+` is kept as a literal plus
/// (the value was produced by [`url_encode`], which escapes spaces). An
/// invalid escape is kept literally.
pub fn url_decode(value: &str) -> String {
    let mut out = String::new();
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
            && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            let byte = u8::from_str_radix(&value[index + 1..index + 3], 16)
                .expect("hex digits checked above");
            out.push(byte as char);
            index += 3;
        } else if bytes[index] == b'%' {
            out.push('%');
            index += 1;
        } else {
            // Push the next character (multibyte-safe).
            let char = value[index..]
                .chars()
                .next()
                .expect("the index is inside the string");
            out.push(char);
            index += char.len_utf8();
        }
    }
    out
}
