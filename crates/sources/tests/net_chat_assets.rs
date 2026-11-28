//! Live provider checks for the chat assets (BTTV, FFZ, 7TV), one per
//! provider, against the well-known channel "forsen" (user id 71092938).
//! Each test is tolerant of a provider outage: a failed fetch prints a
//! note and passes, like the other net_twitch tests.

use sources::EmoteMap;
use sources::Source;
use sources::TwitchSource;

/// The channel user id, or `None` (skip) when even the GQL lookup fails.
async fn forsen_id(source: &TwitchSource) -> Option<String> {
    match source.resolve_channel("forsen").await {
        Ok(channel) => Some(channel.id),
        Err(error) => {
            eprintln!("could not resolve forsen via GQL ({error}), skipping");
            None
        }
    }
}

/// Every parsed URL is https on a provider CDN (the parser promises it;
/// re-check against live data).
fn assert_asset_urls(map: &EmoteMap, provider: &str) {
    for (code, asset) in map {
        assert!(
            asset.url.starts_with("https://"),
            "{provider} URL for {code} is https: {}",
            asset.url
        );
        assert!(!code.is_empty(), "{provider} code is not empty");
    }
}

/// BTTV: the global list is non-empty; the forsen channel part may be.
#[tokio::test]
#[ignore = "net_bttv_chat_assets: hits the public betterttv.net endpoints"]
async fn net_bttv_chat_assets() {
    let source = TwitchSource::web();
    let global = match source.bttv_global_emotes().await {
        Ok(global) => global,
        Err(error) => {
            eprintln!("betterttv.net unreachable ({error}), skipping");
            return;
        }
    };
    assert!(
        !global.is_empty(),
        "the BTTV global list is never empty: {global:?}"
    );
    assert_asset_urls(&global, "bttv global");
    let Some(id) = forsen_id(&source).await else {
        return;
    };
    match source.bttv_channel_emotes(&id).await {
        Ok(channel) => assert_asset_urls(&channel, "bttv channel"),
        Err(error) => eprintln!("BTTV channel part failed ({error}), tolerated"),
    }
}

/// FFZ: the global set is non-empty; the forsen room part may fail.
#[tokio::test]
#[ignore = "net_ffz_chat_assets: hits the public frankerfacez.com endpoints"]
async fn net_ffz_chat_assets() {
    let source = TwitchSource::web();
    let global = match source.ffz_global_emotes().await {
        Ok(global) => global,
        Err(error) => {
            eprintln!("frankerfacez.com unreachable ({error}), skipping");
            return;
        }
    };
    assert!(
        !global.is_empty(),
        "the FFZ global set is never empty: {global:?}"
    );
    assert_asset_urls(&global, "ffz global");
    match source.ffz_room_emotes("forsen").await {
        Ok(room) => assert_asset_urls(&room, "ffz room"),
        Err(error) => eprintln!("FFZ room part failed ({error}), tolerated"),
    }
}

/// 7TV (v3 REST): the global cosmetics are non-empty; the forsen part may
/// fail.
#[tokio::test]
#[ignore = "net_7tv_chat_assets: hits the public 7tv.app v3 endpoints"]
async fn net_7tv_chat_assets() {
    let source = TwitchSource::web();
    let global = match source.seven_tv_global_emotes().await {
        Ok(global) => global,
        Err(error) => {
            eprintln!("7tv.app unreachable ({error}), skipping");
            return;
        }
    };
    assert!(
        !global.is_empty(),
        "the 7TV global cosmetics are never empty: {global:?}"
    );
    assert_asset_urls(&global, "7tv global");
    let Some(id) = forsen_id(&source).await else {
        return;
    };
    match source.seven_tv_channel_emotes(&id).await {
        Ok(channel) => assert_asset_urls(&channel, "7tv channel"),
        Err(error) => eprintln!("7TV channel part failed ({error}), tolerated"),
    }
}
