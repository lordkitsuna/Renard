//! Third-party chat emotes (BTTV, FFZ, 7TV) for one Twitch channel.
//!
//! Each provider is fetched and parsed separately; the caller merges the
//! results and tolerates any provider failing (see `api::ChatAssetsCache`).
//! All returned URLs are validated here: `https` and one of the provider
//! CDNs below, or the entry is dropped. Twitch **badges** are not fetched:
//! the legacy public badge CDN (`badges.twitch.tv`) has been retired (no DNS
//! record) and the Helix badge endpoints require an OAuth token, so no
//! no-auth public badge source exists; the response shape keeps a `badges`
//! map so one can be filled in when credentials exist.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::SourceError;

/// Which third-party provider serves an emote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EmoteProvider {
    /// BetterTTV.
    Bttv,
    /// FrankerFaceZ.
    Ffz,
    /// 7TV.
    #[serde(rename = "7tv")]
    SevenTv,
}

/// One third-party emote: its image URL, provider and whether it is a
/// zero-width emote that overlays the emote before it (FFZ modifiers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteAsset {
    /// The upstream image URL (https, on an allow-listed provider CDN).
    pub url: String,
    /// The provider serving the emote.
    pub provider: EmoteProvider,
    /// Whether the emote renders over the previous emote instead of beside it.
    pub zero_width: bool,
}

/// Emote code to asset. Codes are matched exactly (case-sensitive).
pub type EmoteMap = BTreeMap<String, EmoteAsset>;

/// The only image hosts any asset URL may point at (checked here, proxied
/// by `proxy::ProxyConfig`, whose default allow-list carries the same hosts).
const ASSET_HOSTS: [&str; 4] = [
    "cdn.betterttv.net",
    "cdn.frankerfacez.com",
    "cdn.7tv.app",
    "static-cdn.jtvnw.net",
];

/// The BTTV image size fetched (2x is small and sharp enough for chat).
const BTTV_IMAGE_SIZE: &str = "2x";
/// FFZ image sizes in preference order (key of the `images` object).
const FFZ_IMAGE_KEYS: [&str; 3] = ["2", "1", "4"];
/// 7TV image formats in preference order.
const SEVEN_TV_PREFERRED_FORMATS: [&str; 2] = ["PNG", "WEBP"];

/// Keeps only `https` URLs whose host is a provider CDN, so a malicious or
/// corrupted provider payload can only ever point at the known CDNs.
fn checked_asset_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    ASSET_HOSTS
        .contains(&url.host_str()?)
        .then_some(raw.to_string())
}

/// A Twitch user id is the numeric id from the GQL lookups; anything else
/// never reaches the URL.
fn valid_user_id(user_id: &str) -> bool {
    !user_id.is_empty() && user_id.len() <= 25 && user_id.bytes().all(|b| b.is_ascii_digit())
}

/// Inserts one validated emote into the map; first code wins.
fn insert_emote(emotes: &mut EmoteMap, code: &str, asset: EmoteAsset) {
    if code.is_empty() || code.contains(char::is_whitespace) || code.len() > 64 {
        return;
    }
    emotes.entry(code.to_string()).or_insert(asset);
}

/// One BTTV emote entry (`{id, code}`) into the map. The id goes into the
/// CDN path, so it must look like a BTTV id (hex); anything else is dropped
/// before the URL is even built.
fn insert_bttv(emotes: &mut EmoteMap, entry: &Value) {
    let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty()
        || id.len() > 24
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b.to_ascii_lowercase()))
    {
        return;
    }
    let code = entry
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(url) = checked_asset_url(&format!(
        "https://cdn.betterttv.net/emote/{id}/{BTTV_IMAGE_SIZE}"
    )) else {
        return;
    };
    insert_emote(
        emotes,
        code,
        EmoteAsset {
            url,
            provider: EmoteProvider::Bttv,
            zero_width: false,
        },
    );
}

/// Parses the BTTV global emote list: a JSON array of `{id, code}`.
pub fn parse_bttv_global(value: &Value) -> EmoteMap {
    let mut emotes = EmoteMap::new();
    if let Some(list) = value.as_array() {
        for entry in list {
            insert_bttv(&mut emotes, entry);
        }
    }
    emotes
}

/// Parses the BTTV user document (`{channelEmotes: [...], globalEmotes:
/// [...]}`); the global list is merged too so one call covers a channel.
pub fn parse_bttv_user(value: &Value) -> EmoteMap {
    let mut emotes = EmoteMap::new();
    for key in ["channelEmotes", "globalEmotes"] {
        if let Some(list) = value.get(key).and_then(Value::as_array) {
            for entry in list {
                insert_bttv(&mut emotes, entry);
            }
        }
    }
    emotes
}

/// Parses one FFZ emote entry (`{name, modifier, urls: {"1"|"2"|"4":
/// "https://cdn.frankerfacez.com/emote/<id>/<size>"}}`). Older documents
/// carry protocol-relative `images` URLs; `https:` is prepended to those
/// before the host check.
fn insert_ffz(emotes: &mut EmoteMap, entry: &Value) {
    let code = entry
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let images = entry
        .get("urls")
        .and_then(Value::as_object)
        .or_else(|| entry.get("images").and_then(Value::as_object));
    let images = match images {
        Some(images) => images,
        None => return,
    };
    let url = FFZ_IMAGE_KEYS
        .iter()
        .filter_map(|key| images.get(*key).and_then(Value::as_str))
        .chain(images.values().filter_map(Value::as_str))
        .find_map(|raw| {
            let absolute = if raw.starts_with("//") {
                format!("https:{raw}")
            } else {
                raw.to_string()
            };
            checked_asset_url(&absolute)
        });
    let Some(url) = url else { return };
    let zero_width = entry
        .get("modifier")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    insert_emote(
        emotes,
        code,
        EmoteAsset {
            url,
            provider: EmoteProvider::Ffz,
            zero_width,
        },
    );
}

/// Parses an FFZ `set/global` or `room/<login>` document: emotes live in
/// `sets`, a map of set id to set object, each carrying an `emoticons`
/// array (older documents mapped the id straight to the array).
pub fn parse_ffz_sets(value: &Value) -> EmoteMap {
    let mut emotes = EmoteMap::new();
    let sets = match value.get("sets").and_then(Value::as_object) {
        Some(sets) => sets,
        None => return emotes,
    };
    for set in sets.values() {
        let list = set
            .get("emoticons")
            .and_then(Value::as_array)
            .or_else(|| set.as_array());
        for entry in list.into_iter().flatten() {
            insert_ffz(&mut emotes, entry);
        }
    }
    emotes
}

/// Picks the file of a 7TV cosmetic: preferred format at the largest size,
/// else any file on the CDN.
fn seven_tv_file_url(files: &[Value]) -> Option<String> {
    let mut fallback: Option<String> = None;
    for format in SEVEN_TV_PREFERRED_FORMATS {
        let mut best: Option<(i64, String)> = None;
        for file in files {
            if file.get("format").and_then(Value::as_str) != Some(format) {
                continue;
            }
            let Some(url) = file
                .get("url")
                .and_then(Value::as_str)
                .and_then(checked_asset_url)
            else {
                continue;
            };
            let size = file.get("size").and_then(Value::as_i64).unwrap_or(0);
            if best.as_ref().is_none_or(|(known, _)| size > *known) {
                best = Some((size, url));
            }
        }
        if let Some((_, url)) = best {
            return Some(url);
        }
    }
    for file in files {
        if let Some(url) = file
            .get("url")
            .and_then(Value::as_str)
            .and_then(checked_asset_url)
        {
            fallback = Some(url);
        }
    }
    fallback
}

/// Parses a 7TV v3 cosmetics document (global or one user): an array of
/// `{name, files: [{url, size, format}]}`.
pub fn parse_7tv_cosmetics(value: &Value) -> EmoteMap {
    let mut emotes = EmoteMap::new();
    let Some(list) = value.as_array() else {
        return emotes;
    };
    for entry in list {
        let code = entry
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(files) = entry.get("files").and_then(Value::as_array) else {
            continue;
        };
        let Some(url) = seven_tv_file_url(files) else {
            continue;
        };
        insert_emote(
            &mut emotes,
            code,
            EmoteAsset {
                url,
                provider: EmoteProvider::SevenTv,
                zero_width: false,
            },
        );
    }
    emotes
}

/// The largest provider answer read, in bytes: far above any real emote
/// document, low enough that a hostile provider cannot fill memory.
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// One GET returning a JSON body of at most [`MAX_BODY_BYTES`]; 404 ->
/// NotFound, 429 -> Throttled.
async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value, SourceError> {
    let mut response = http
        .get(url)
        .send()
        .await
        .map_err(|error| SourceError::Other(format!("{error}")))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(SourceError::NotFound);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(SourceError::Throttled);
    }
    if !status.is_success() {
        return Err(SourceError::Other(format!("status {}", status.as_u16())));
    }
    let too_large = || SourceError::Other("emote provider answer too large".to_owned());
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(too_large());
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| SourceError::Other(format!("{error}")))?
    {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|error| SourceError::Other(format!("{error}")))
}

impl super::TwitchSource {
    /// BTTV's global emote set.
    pub async fn bttv_global_emotes(&self) -> Result<EmoteMap, SourceError> {
        let value = get_json(
            &self.http,
            "https://api.betterttv.net/3/cached/emotes/global",
        )
        .await?;
        Ok(parse_bttv_global(&value))
    }

    /// BTTV's emotes for one channel by numeric Twitch user id.
    pub async fn bttv_channel_emotes(&self, user_id: &str) -> Result<EmoteMap, SourceError> {
        if !valid_user_id(user_id) {
            return Err(SourceError::NotFound);
        }
        let value = get_json(
            &self.http,
            &format!("https://api.betterttv.net/3/cached/users/twitch/{user_id}"),
        )
        .await?;
        Ok(parse_bttv_user(&value))
    }

    /// FFZ's global emote set.
    pub async fn ffz_global_emotes(&self) -> Result<EmoteMap, SourceError> {
        let value = get_json(&self.http, "https://api.frankerfacez.com/v1/set/global").await?;
        Ok(parse_ffz_sets(&value))
    }

    /// FFZ's emotes for one channel (by login; the room endpoint is keyed
    /// by login or channel id).
    pub async fn ffz_room_emotes(&self, login: &str) -> Result<EmoteMap, SourceError> {
        let login = super::parse_login(login).ok_or(SourceError::NotFound)?;
        let value = get_json(
            &self.http,
            &format!("https://api.frankerfacez.com/v1/room/{login}"),
        )
        .await?;
        Ok(parse_ffz_sets(&value))
    }

    /// 7TV's global cosmetics (v3 REST).
    pub async fn seven_tv_global_emotes(&self) -> Result<EmoteMap, SourceError> {
        let value = get_json(&self.http, "https://7tv.app/v3/cosmetics/global").await?;
        Ok(parse_7tv_cosmetics(&value))
    }

    /// 7TV's cosmetics for one channel by numeric Twitch user id (v3 REST).
    pub async fn seven_tv_channel_emotes(&self, user_id: &str) -> Result<EmoteMap, SourceError> {
        if !valid_user_id(user_id) {
            return Err(SourceError::NotFound);
        }
        let value = get_json(
            &self.http,
            &format!("https://7tv.app/v3/cosmetics/users/{user_id}"),
        )
        .await?;
        Ok(parse_7tv_cosmetics(&value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("the fixture is valid JSON")
    }

    const BTTV_USER_FIXTURE: &str = r#"{
        "id":"5580c02e51a9007ca25a2afd",
        "channelEmotes":[
            {"id":"54fa8f1401e468494b85b537","code":":tf:","imageType":"png","animated":false},
            {"id":"bad id/../x","code":"EVIL","imageType":"png"}
        ],
        "globalEmotes":[
            {"id":"5e9f1f4c22221a001453e5ba","code":"gachiHYPER","imageType":"gif"}
        ],
        "avatarUrl":"https://cdn.betterttv.net/avatar/x"
    }"#;

    const FFZ_FIXTURE: &str = r#"{
        "default_sets":[3],
        "sets":{
            "3":{"id":3,"title":"Global","emoticons":[
                {"id":1,"name":"forsenE","modifier":false,
                 "urls":{"1":"https://cdn.frankerfacez.com/emote/1/1","2":"https://cdn.frankerfacez.com/emote/1/2"}},
                {"id":2,"name":"zzzOverlay","modifier":true,
                 "urls":{"1":"https://cdn.frankerfacez.com/emote/2/1"}},
                {"id":3,"name":"evil","urls":{"1":"https://evil.example/x"}},
                {"id":4,"name":"legacy","modifier":false,
                 "images":{"1":"//cdn.frankerfacez.com/emote/4/1"}}
            ]}
        }
    }"#;

    const SEVEN_TV_FIXTURE: &str = r#"[
        {"id":"1","name":"pepeL","visibility":0,"style":0,
         "files":[{"url":"https://cdn.7tv.app/emote/1/1x.avif","format":"AVIF","size":1},
                  {"url":"https://cdn.7tv.app/emote/1/2x.webp","format":"WEBP","size":2},
                  {"url":"https://cdn.7tv.app/emote/1/4x.webp","format":"WEBP","size":4}]},
        {"id":"2","name":"evil","files":[{"url":"https://evil.example/x","format":"PNG","size":2}]},
        {"id":"3","name":"noFiles"},
        {"id":"4","name":"avifOnly","files":[{"url":"https://cdn.7tv.app/emote/4/2x.avif","format":"AVIF","size":2}]}
    ]"#;

    #[test]
    fn bttv_user_fixtures() {
        let emotes = parse_bttv_user(&json(BTTV_USER_FIXTURE));
        let tf = emotes
            .get(":tf:")
            .expect("the channel emote is parsed with its image");
        assert_eq!(
            tf.url,
            "https://cdn.betterttv.net/emote/54fa8f1401e468494b85b537/2x"
        );
        assert_eq!(tf.provider, EmoteProvider::Bttv);
        assert!(!tf.zero_width);
        assert!(
            emotes.contains_key("gachiHYPER"),
            "the user document's globalEmotes are merged: {emotes:?}"
        );
        assert!(
            !emotes.contains_key("EVIL"),
            "a crafted id cannot escape the CDN host"
        );
        assert_eq!(parse_bttv_user(&json("[]")), EmoteMap::new());
        assert_eq!(parse_bttv_user(&json("{}")), EmoteMap::new());
        assert_eq!(parse_bttv_user(&json("null")), EmoteMap::new());
    }

    #[test]
    fn bttv_global_fixtures() {
        let emotes = parse_bttv_global(&json(
            r#"[{"id":"54fa8f1401e468494b85b537","code":":tf:"},{"code":"noId"},"junk"]"#,
        ));
        assert_eq!(emotes.len(), 1, "only the complete entry survives");
        assert_eq!(parse_bttv_global(&json("{}")), EmoteMap::new());
        assert_eq!(parse_bttv_global(&json("[]")), EmoteMap::new());
    }

    #[test]
    fn ffz_fixtures() {
        let emotes = parse_ffz_sets(&json(FFZ_FIXTURE));
        let forsen_e = emotes
            .get("forsenE")
            .expect("the set's emote is parsed from https-prefixed images");
        assert_eq!(forsen_e.url, "https://cdn.frankerfacez.com/emote/1/2");
        assert_eq!(forsen_e.provider, EmoteProvider::Ffz);
        assert!(!forsen_e.zero_width);
        let overlay = emotes
            .get("zzzOverlay")
            .expect("the zero-width emote is parsed");
        assert!(
            overlay.zero_width,
            "modifier: true marks a zero-width emote"
        );
        let legacy = emotes
            .get("legacy")
            .expect("legacy protocol-relative images URLs still work");
        assert_eq!(legacy.url, "https://cdn.frankerfacez.com/emote/4/1");
        assert!(
            !emotes.contains_key("evil"),
            "a non-CDN image host is dropped"
        );
        assert_eq!(parse_ffz_sets(&json("{}")), EmoteMap::new());
        assert_eq!(
            parse_ffz_sets(&json("{\"sets\": \"broken\"}")),
            EmoteMap::new()
        );
    }

    #[test]
    fn seven_tv_fixtures() {
        let emotes = parse_7tv_cosmetics(&json(SEVEN_TV_FIXTURE));
        let pepe = emotes
            .get("pepeL")
            .expect("the emote is parsed with a preferred-format file");
        assert_eq!(pepe.url, "https://cdn.7tv.app/emote/1/4x.webp");
        assert_eq!(pepe.provider, EmoteProvider::SevenTv);
        assert!(
            !emotes.contains_key("evil"),
            "a non-CDN file host is dropped"
        );
        assert!(
            emotes.contains_key("avifOnly"),
            "any CDN file is a usable fallback"
        );
        assert!(!emotes.contains_key("noFiles"));
        assert_eq!(parse_7tv_cosmetics(&json("{}")), EmoteMap::new());
        assert_eq!(parse_7tv_cosmetics(&json("[]")), EmoteMap::new());
    }

    #[test]
    fn provider_serializes_as_contract() {
        assert_eq!(
            serde_json::to_string(&EmoteProvider::SevenTv).expect("a string"),
            "\"7tv\""
        );
        let asset = EmoteAsset {
            url: "https://cdn.7tv.app/emote/1/2x.webp".to_string(),
            provider: EmoteProvider::Ffz,
            zero_width: true,
        };
        let value: Value = serde_json::to_value(&asset).expect("an object");
        assert_eq!(value["zeroWidth"], serde_json::json!(true));
        assert_eq!(value["provider"], serde_json::json!("ffz"));
    }

    #[test]
    fn user_ids_are_validated_before_the_url() {
        assert!(valid_user_id("141225383"));
        for bad in ["", "141225383/../x", "id 1", &"7".repeat(26)] {
            assert!(!valid_user_id(bad), "{bad} is not a user id");
        }
    }

    #[test]
    fn emote_codes_are_contained() {
        let mut emotes = EmoteMap::new();
        insert_emote(&mut emotes, "ok", asset("a"));
        insert_emote(&mut emotes, "", asset("b"));
        insert_emote(&mut emotes, "two words", asset("c"));
        insert_emote(&mut emotes, &"x".repeat(65), asset("d"));
        assert_eq!(emotes.keys().collect::<Vec<_>>(), vec!["ok"]);
    }

    fn asset(id: &str) -> EmoteAsset {
        EmoteAsset {
            url: format!("https://cdn.7tv.app/emote/{id}/2x.webp"),
            provider: EmoteProvider::SevenTv,
            zero_width: false,
        }
    }

    #[test]
    fn url_check_keeps_only_https_on_the_cdns() {
        for host in ASSET_HOSTS {
            assert!(checked_asset_url(&format!("https://{host}/x")).is_some());
        }
        for bad in [
            "http://cdn.7tv.app/x",
            "https://evil.example/x",
            "https://cdn.7tv.app.evil.example/x",
            "ftp://cdn.7tv.app/x",
            "not a url",
        ] {
            assert!(checked_asset_url(bad).is_none(), "{bad} is rejected");
        }
    }
}
