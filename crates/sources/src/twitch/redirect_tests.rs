use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

fn allowed(url: &str) -> bool {
    is_twitch_url(&Url::parse(url).expect("a valid test url"))
}

#[test]
fn twitch_hosts_and_subdomains_are_allowed() {
    for url in [
        "https://twitch.tv/x",
        "https://www.twitch.tv/x",
        "https://gql.twitch.tv/gql",
        "https://usher.ttvnw.net/api/channel/hls/a.m3u8",
        "https://video-weaver.fra05.hls.ttvnw.net/v1/playlist/a.m3u8",
        "https://static-cdn.jtvnw.net/a.png",
        "https://d1m7jfoe9zdc1j.cloudfront.net/a/index-dvr.m3u8",
        "https://GQL.Twitch.TV/gql",
        "https://usher.ttvnw.net./x",
    ] {
        assert!(allowed(url), "{url} should be allowed");
    }
}

#[test]
fn other_hosts_and_schemes_are_refused() {
    for url in [
        "http://gql.twitch.tv/gql",
        "https://eviltwitch.tv/x",
        "https://twitch.tv.example.com/x",
        "https://example.com/twitch.tv",
        "https://nottvnw.net/x",
        "https://cloudfront.net.evil.org/x",
        "https://127.0.0.1/x",
        "https://[::1]/x",
        "ftp://twitch.tv/x",
        "https://localhost/x",
    ] {
        assert!(!allowed(url), "{url} should be refused");
    }
}

/// A local server whose every answer redirects to its own `/next` path
/// over plain http; counts the requests it received.
async fn redirecting_server() -> (Url, Arc<AtomicUsize>) {
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let served = Arc::clone(&count);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            served.fetch_add(1, Ordering::SeqCst);
            let mut buffer = [0_u8; 4096];
            let _ = socket.read(&mut buffer).await;
            let answer = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{addr}/next\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = socket.write_all(answer.as_bytes()).await;
        }
    });
    (Url::parse(&format!("http://{addr}/start")).unwrap(), count)
}

#[tokio::test]
async fn a_redirect_off_twitch_is_not_followed() {
    let (url, count) = redirecting_server().await;
    let client = reqwest::Client::builder()
        .redirect(twitch_redirect_policy())
        .build()
        .unwrap();
    let response = client.get(url).send().await.unwrap();
    assert_eq!(response.status().as_u16(), 302, "the 3xx comes back");
    assert_eq!(count.load(Ordering::SeqCst), 1, "no request to the target");
}

#[test]
fn https_redirects_on_the_same_host_are_followed() {
    let url = |text: &str| Url::parse(text).expect("a valid url");
    let from = url("https://api.betterttv.net/3/cached/emotes/global");
    assert!(stays_on_host(
        &from,
        &url("https://api.betterttv.net/3/other")
    ));
    assert!(!stays_on_host(
        &from,
        &url("http://api.betterttv.net/3/other")
    ));
    assert!(!stays_on_host(&from, &url("https://evil.example/3/other")));
    assert!(!stays_on_host(&from, &url("https://cdn.betterttv.net/x")));
}
