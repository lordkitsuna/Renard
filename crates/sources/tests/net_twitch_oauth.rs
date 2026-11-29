//! Network test for the Twitch OAuth device flow: it starts a real device
//! authorization against the public Twitch endpoint and checks the shape of
//! the answer. It never polls (nothing authorises it) and never prints the
//! device code or any token.

use sources::TwitchOAuthClient;

#[tokio::test]
#[ignore = "net_twitch_device_flow_start: hits the public Twitch OAuth device endpoint"]
async fn net_twitch_device_flow_start() {
    let client = TwitchOAuthClient::web();
    let flow = client
        .start_device()
        .await
        .expect("Twitch starts a device flow");
    assert!(!flow.user_code.is_empty(), "the user code is not empty");
    assert!(
        flow.user_code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ')),
        "the user code is short-code shaped"
    );
    assert!(
        flow.verification_uri.starts_with("https://"),
        "the verification uri is https"
    );
    assert!(flow.expires_in.as_secs() > 0, "the flow has a lifetime");
    assert!(
        !flow.device_code.is_empty(),
        "the device code came back (value not printed)"
    );
}
