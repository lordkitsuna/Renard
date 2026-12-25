use super::device_name;

#[test]
fn a_device_name_is_short_visible_text() {
    let longest = "x".repeat(64);
    let too_long = "x".repeat(65);
    let cases = [
        ("Pixel 9", Some("Pixel 9")),
        ("  Küchentablet ", Some("Küchentablet")),
        (longest.as_str(), Some(longest.as_str())),
        (too_long.as_str(), None),
        ("   ", None),
        ("a\nb", None),
    ];
    for (raw, expected) in cases {
        assert_eq!(device_name(raw), expected, "{raw:?}");
    }
}
