use super::last_chars;

#[test]
fn last_chars_never_cuts_inside_a_character() {
    // "é" is two bytes: a 3-byte budget would start inside the first one.
    assert_eq!(last_chars("éé", 3), "é");
    // U+FFFD (lossy stderr) is three bytes.
    assert_eq!(last_chars("a\u{fffd}b", 3), "b");
    assert_eq!(last_chars("short", 200), "short");
    assert_eq!(last_chars("abcdef", 2), "ef");
}
