use db::FeedBefore;

use super::decode_before;

#[test]
fn a_position_is_time_service_and_id() {
    let decoded = decode_before("1700000000000.youtube.a.b-c_1");
    assert_eq!(
        decoded,
        Some(FeedBefore {
            uploaded_ms: 1_700_000_000_000,
            service: "youtube".to_owned(),
            video_id: "a.b-c_1".to_owned(),
        }),
        "the id may contain the separator"
    );
    for raw in ["", "x.youtube.id", "1.youtube", "1..id", "1.youtube."] {
        assert_eq!(decode_before(raw), None, "{raw:?}");
    }
}
