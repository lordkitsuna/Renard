use tokio::io::{AsyncReadExt as _, DuplexStream};

use super::*;

/// A client and the far ends of its pipe: what it wrote (the browser's
/// descriptor 3) and where the browser's answers go (descriptor 4).
fn connected() -> (Cdp, DuplexStream, DuplexStream) {
    let (writer, commands) = tokio::io::duplex(1 << 16);
    let (answers, reader) = tokio::io::duplex(1 << 16);
    let cdp = Cdp::new(Box::new(reader), Box::new(writer));
    (cdp, commands, answers)
}

#[tokio::test]
async fn a_frame_is_json_ended_by_one_nul() {
    let mut written = Vec::new();
    write_frame(&mut written, r#"{"id":1}"#)
        .await
        .expect("writes");
    assert_eq!(written, b"{\"id\":1}\0");
}

#[tokio::test]
async fn frames_are_split_at_their_nul_bytes() {
    let wire: &[u8] = b"{\"a\":1}\0{\"b\":2}\0";
    let mut reader = BufReader::new(wire);
    assert_eq!(
        read_frame(&mut reader).await.expect("reads"),
        Some(b"{\"a\":1}".to_vec())
    );
    assert_eq!(
        read_frame(&mut reader).await.expect("reads"),
        Some(b"{\"b\":2}".to_vec())
    );
    assert_eq!(
        read_frame(&mut reader).await.expect("reads"),
        None,
        "a clean end"
    );
}

#[tokio::test]
async fn a_pipe_closed_inside_a_message_is_an_error() {
    let wire: &[u8] = b"{\"a\":";
    let mut reader = BufReader::new(wire);
    assert!(read_frame(&mut reader).await.is_err(), "a cut message");
}

#[tokio::test]
async fn a_frame_arriving_in_pieces_is_read_whole() {
    let (mut sender, receiver) = tokio::io::duplex(4);
    let mut reader = BufReader::new(receiver);
    let writing = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt as _;
        for piece in [&b"{\"lo"[..], b"ng\":", b"true", b"}\0"] {
            sender.write_all(piece).await.expect("writes");
        }
    });
    assert_eq!(
        read_frame(&mut reader).await.expect("reads"),
        Some(b"{\"long\":true}".to_vec())
    );
    writing.await.expect("the writer finished");
}

#[tokio::test]
async fn a_call_returns_its_answer_and_queues_the_events_before_it() {
    let (mut cdp, mut commands, mut answers) = connected();
    let browser = tokio::spawn(async move {
        let mut reader = BufReader::new(&mut commands);
        let command = read_frame(&mut reader)
            .await
            .expect("reads")
            .expect("a frame");
        let command: Value = serde_json::from_slice(&command).expect("json");
        assert_eq!(command["method"], "Target.getTargets", "{command}");
        assert_eq!(command["sessionId"], "S1", "{command}");
        let event = json!({ "method": "Page.loadEventFired", "params": {} });
        let answer = json!({ "id": command["id"], "result": { "ok": true } });
        for message in [event, answer] {
            write_frame(&mut answers, &message.to_string())
                .await
                .expect("writes");
        }
    });
    let result = cdp
        .call(Some("S1"), "Target.getTargets", json!({}))
        .await
        .expect("an answer");
    assert_eq!(result, json!({ "ok": true }));
    let event = cdp.next_event().await.expect("the queued event");
    assert_eq!(event["method"], "Page.loadEventFired");
    browser.await.expect("the fake browser finished");
    assert!(!cdp.is_broken());
}

#[tokio::test]
async fn an_error_answer_fails_the_call_but_keeps_the_connection() {
    let (mut cdp, mut commands, mut answers) = connected();
    let browser = tokio::spawn(async move {
        let mut reader = BufReader::new(&mut commands);
        let command = read_frame(&mut reader)
            .await
            .expect("reads")
            .expect("a frame");
        let command: Value = serde_json::from_slice(&command).expect("json");
        let answer = json!({ "id": command["id"], "error": { "message": "no such target" } });
        write_frame(&mut answers, &answer.to_string())
            .await
            .expect("writes");
    });
    let result = cdp.call(None, "Target.attachToTarget", json!({})).await;
    assert!(
        matches!(result, Err(AttestError::Devtools(_))),
        "{result:?}"
    );
    browser.await.expect("the fake browser finished");
    assert!(!cdp.is_broken(), "an error answer is a normal answer");
}

#[tokio::test]
async fn a_call_without_an_answer_times_out_and_breaks_the_connection() {
    let (cdp, mut commands, _answers) = connected();
    let mut cdp = cdp.with_call_timeout(Duration::from_millis(50));
    let result = cdp.call(None, "Storage.getCookies", json!({})).await;
    assert!(
        matches!(&result, Err(AttestError::DevtoolsTimeout(method)) if method == "Storage.getCookies"),
        "{result:?}"
    );
    assert!(cdp.is_broken(), "a hung browser is not asked again");
    let again = cdp.call(None, "Browser.getVersion", json!({})).await;
    assert!(matches!(again, Err(AttestError::Devtools(_))), "{again:?}");
    let mut sent = vec![0; 4096];
    let read = commands.read(&mut sent).await.expect("reads");
    let sent = String::from_utf8_lossy(&sent[..read]);
    assert_eq!(
        sent.matches('\0').count(),
        1,
        "only the first command was sent: {sent}"
    );
}

#[tokio::test]
async fn a_closed_pipe_fails_the_call_and_breaks_the_connection() {
    let (mut cdp, _commands, answers) = connected();
    drop(answers);
    let result = cdp.call(None, "Browser.getVersion", json!({})).await;
    assert!(
        matches!(result, Err(AttestError::Devtools(_))),
        "{result:?}"
    );
    assert!(cdp.is_broken());
}
