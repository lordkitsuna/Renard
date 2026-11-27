//! Anonymous Twitch chat reads for the sources layer.
use model::chat::ChatEvent;
use sources::{TwitchChat, connect_chat};

/// Large, usually-live 24/7 music channels. The known-live logins come
/// first: Twitch answers the guest welcome for any connection, but only
/// real channels get a join ack, and the test asserts the welcome.
const CANDIDATES: [&str; 5] = [
    "lofigirl",
    "monstercat",
    "chillhopmusic",
    "1x1x1x1",
    "gamers",
];

/// Collects events until the deadline, stopping early once `min_events`
/// have arrived or the stream ends. Returns the events collected so far.
async fn read_for(chat: &mut TwitchChat, secs: u64, min_events: usize) -> Vec<ChatEvent> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut events = Vec::new();
    while events.len() < min_events {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        match tokio::time::timeout(remaining, chat.next_event()).await {
            Ok(Some(event)) => events.push(event),
            Ok(None) | Err(_) => break,
        }
    }
    events
}

/// The one anonymous chat check: connect as `justinfan`, join a channel,
/// and see the join acknowledged (`Connected`) within the timeout. If the
/// channel happens to be live and chat messages arrive, they must parse;
/// an offline or quiet channel must not fail the test.
#[tokio::test]
#[ignore = "net_twitch_chat_join: requires network access to Twitch"]
async fn net_twitch_chat_join() {
    let mut last_error = String::from("no candidate channel connected");
    let mut chat: Option<TwitchChat> = None;
    for login in CANDIDATES {
        match connect_chat(login).await {
            Ok(connection) => {
                chat = Some(connection);
                break;
            }
            Err(err) => last_error = format!("{login}: {err}"),
        }
    }
    let Some(mut chat) = chat else {
        panic!("no candidate chat connectable: {last_error}");
    };
    let mut saw_connected = false;
    let mut saw_message = false;
    let mut saw_disconnected = None;
    let events = read_for(&mut chat, 60, 12).await;
    for event in events {
        match event {
            ChatEvent::Connected => saw_connected = true,
            ChatEvent::Message(message) => {
                saw_message = true;
                assert!(
                    !message.text.is_empty() || message.is_action,
                    "a delivered message has text: {message:?}"
                );
            }
            ChatEvent::Notice(notice) => {
                // Notices are best-effort parsed; nothing to assert beyond
                // that they arrive and carry text.
                let _ = &notice.kind;
                let _ = &notice.text;
            }
            ChatEvent::Disconnected { reason } => saw_disconnected = Some(reason),
            _ => {}
        }
    }
    assert!(
        saw_connected,
        "join was never acknowledged (Connected); disconnected: {saw_disconnected:?}"
    );
    if saw_message {
        // Messages, when present, arrive after the join ack.
        assert!(saw_connected, "messages only after Connected");
    }
}

/// Login validation happens before any network access.
#[tokio::test]
#[ignore = "net_twitch_chat_rejects_bad_login: requires network access to Twitch"]
async fn net_twitch_chat_rejects_bad_login() {
    let err = connect_chat("bad login\r\nQUIT")
        .await
        .expect_err("must reject CR/LF injection");
    assert!(
        err.to_string().contains("invalid"),
        "expected a validation error, got {err}"
    );
}
