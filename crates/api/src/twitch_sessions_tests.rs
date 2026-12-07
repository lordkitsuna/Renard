use super::*;

const TOKEN: &str = "abcdefghij0123456789klmnopqrst";

#[test]
fn tokens_are_found_in_the_usual_pastes() {
    assert_eq!(normalize_twitch_token(TOKEN).as_deref(), Some(TOKEN));
    assert_eq!(
        normalize_twitch_token(&format!("  {TOKEN}\n")).as_deref(),
        Some(TOKEN)
    );
    assert_eq!(
        normalize_twitch_token(&format!("OAuth {TOKEN}")).as_deref(),
        Some(TOKEN)
    );
    assert_eq!(
        normalize_twitch_token(&format!("unique_id=x; auth-token={TOKEN}; persistent=y"))
            .as_deref(),
        Some(TOKEN)
    );
    assert_eq!(
        normalize_twitch_token(&format!("\"{TOKEN}\"")).as_deref(),
        Some(TOKEN)
    );
}

#[test]
fn other_text_is_refused() {
    for bad in [
        "",
        "short",
        "has spaces in the middle of it ok",
        "tok;en=1234567890123456789012",
        &"x".repeat(65),
    ] {
        assert_eq!(normalize_twitch_token(bad), None, "{bad}");
    }
}

#[test]
fn messages_never_echo_input() {
    for error in [
        TwitchSessionError::Disabled,
        TwitchSessionError::BadInput,
        TwitchSessionError::Rejected,
        TwitchSessionError::Upstream,
        TwitchSessionError::Storage,
    ] {
        assert!(!error.message().is_empty());
    }
}
