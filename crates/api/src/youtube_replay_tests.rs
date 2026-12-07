use model::chat::{ChatMessage, ChatNotice};

use super::*;

fn message(text: &str) -> ChatEvent {
    ChatEvent::Message(ChatMessage {
        id: "m".to_owned(),
        ts_ms: 1,
        user_id: "UC1".to_owned(),
        login: "fan".to_owned(),
        display_name: "@fan".to_owned(),
        color: None,
        badges: Vec::new(),
        text: text.to_owned(),
        emotes: Vec::new(),
        reply_to: None,
        is_action: false,
    })
}

#[test]
fn messages_carry_their_offset_in_seconds() {
    let value = message_json(61_999, message("hi")).expect("a message");
    assert_eq!(value["offsetSeconds"], 61);
    assert_eq!(value["text"], "hi");
    assert_eq!(value["displayName"], "@fan");
}

#[test]
fn only_messages_are_replayed() {
    let notice = ChatEvent::Notice(ChatNotice {
        kind: model::chat::ChatNoticeKind::Other,
        text: "x".to_owned(),
        user: None,
    });
    assert!(message_json(0, notice).is_none());
    assert!(message_json(0, ChatEvent::Connected).is_none());
}

#[test]
fn cursors_are_token_shaped() {
    assert!(valid_cursor("op2w0wQhGh5DZzBTSkhjS0FBQ"));
    assert!(valid_cursor("abc%3D%3D_-="));
    assert!(!valid_cursor(""));
    assert!(!valid_cursor("has space"));
    assert!(!valid_cursor("a/b"));
    assert!(!valid_cursor(&"a".repeat(MAX_CURSOR_LEN + 1)));
}
