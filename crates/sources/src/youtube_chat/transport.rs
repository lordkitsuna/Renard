//! The thin HTTP seam of the YouTube live chat reader: a trait the poll
//! loop calls, plus the real `reqwest` implementation. Everything else in
//! this module is pure, so tests drive the loop with a fake transport.

use std::time::Duration;

use serde_json::{Value, json};

use crate::youtube_chat::YoutubeChatError;

const YOUTUBE_HOME: &str = "https://www.youtube.com";
const YOUTUBEI_URL: &str = "https://www.youtube.com/youtubei/v1/";
const PRETTY_PRINT_OFF: &str = "prettyPrint=false";
const CONSENT_COOKIE: &str = "SOCS=CAISAiAD";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";

/// Innertube web client identity, matching the values the vendored
/// RustyPipe client sends for `ClientType::Desktop`.
const CLIENT_NAME: &str = "WEB";
const CLIENT_VERSION: &str = "2.20241216.05.00";

/// Timeout for establishing a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Timeout between consecutive reads of a response.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// How many bytes of a non-success upstream body to quote in an error.
const UPSTREAM_DETAIL_BYTES: usize = 160;

/// A minimal innertube client context; anonymous, no visitor data.
pub(crate) fn context(visitor_data: Option<&str>) -> Value {
    let mut client = json!({
        "clientName": CLIENT_NAME,
        "clientVersion": CLIENT_VERSION,
        "hl": "en",
        "gl": "US",
        "platform": "DESKTOP",
        "timeZone": "UTC",
        "utcOffsetMinutes": 0,
    });
    if let Some(data) = visitor_data {
        client["visitorData"] = json!(data);
    }
    json!({ "context": { "client": client }, "user": {} })
}

/// The two requests the poll loop needs; implement this to fake the wire.
pub(crate) trait ChatTransport: Send + Sync {
    /// POST a JSON body to `youtubei/v1/<endpoint>?prettyPrint=false`.
    fn post_json(
        &self,
        endpoint: &str,
        body: &Value,
    ) -> impl std::future::Future<Output = Result<Value, YoutubeChatError>> + Send;

    /// GET a YouTube page and return its parsed `ytInitialData`.
    fn yt_initial_data(
        &self,
        path: &str,
        query: &str,
    ) -> impl std::future::Future<Output = Result<Value, YoutubeChatError>> + Send;
}
/// The real transport: one pooled `reqwest::Client`, no cookies beyond the
/// consent banner dismissal YouTube expects from EU-unaware servers.
#[derive(Debug)]
pub(crate) struct HttpTransport {
    http: reqwest::Client,
}

impl HttpTransport {
    pub(crate) fn new() -> Result<Self, YoutubeChatError> {
        // Without timeouts a hung request would stall the poll loop
        // forever, with no `Disconnected` for the consumer.
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(|err| YoutubeChatError::Other(err.to_string()))?;
        Ok(Self { http })
    }
}

impl ChatTransport for HttpTransport {
    async fn post_json(&self, endpoint: &str, body: &Value) -> Result<Value, YoutubeChatError> {
        let url = format!("{YOUTUBEI_URL}{endpoint}?{PRETTY_PRINT_OFF}");
        let encoded =
            serde_json::to_string(body).map_err(|err| YoutubeChatError::Other(err.to_string()))?;
        let response = self
            .http
            .post(&url)
            .header(reqwest::header::ORIGIN, YOUTUBE_HOME)
            .header(reqwest::header::REFERER, YOUTUBE_HOME)
            .header(reqwest::header::COOKIE, CONSENT_COOKIE)
            .header("X-YouTube-Client-Name", "1")
            .header("X-YouTube-Client-Version", CLIENT_VERSION)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(encoded)
            .send()
            .await
            .map_err(|err| YoutubeChatError::Other(err.to_string()))?;
        read_json_response(response, endpoint).await
    }

    async fn yt_initial_data(&self, path: &str, query: &str) -> Result<Value, YoutubeChatError> {
        let url = format!("{YOUTUBE_HOME}{path}?{query}");
        let response = self
            .http
            .get(&url)
            .header(reqwest::header::COOKIE, CONSENT_COOKIE)
            .send()
            .await
            .map_err(|err| YoutubeChatError::Other(err.to_string()))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(YoutubeChatError::NotFound);
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(YoutubeChatError::Throttled);
        }
        if !status.is_success() {
            return Err(YoutubeChatError::Other(format!("{path} returned {status}")));
        }
        let text = response
            .text()
            .await
            .map_err(|err| YoutubeChatError::Other(err.to_string()))?;
        let mut data = extract_initial_data(&text)
            .ok_or_else(|| YoutubeChatError::Other(format!("{path} carried no ytInitialData")))?;
        if let Some(visitor) = extract_visitor_data(&text) {
            data["visitorData"] = json!(visitor);
        }
        Ok(data)
    }
}

/// Turn a successful (or failing) youtubei response into parsed JSON.
async fn read_json_response(
    response: reqwest::Response,
    endpoint: &str,
) -> Result<Value, YoutubeChatError> {
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(YoutubeChatError::NotFound);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status == reqwest::StatusCode::FORBIDDEN
    {
        return Err(YoutubeChatError::Throttled);
    }
    let text = response
        .text()
        .await
        .map_err(|err| YoutubeChatError::Other(err.to_string()))?;
    if !status.is_success() {
        let detail = truncate_utf8(&text, UPSTREAM_DETAIL_BYTES);
        return Err(YoutubeChatError::Other(format!(
            "{endpoint} returned {status}: {detail}"
        )));
    }
    serde_json::from_str(&text)
        .map_err(|err| YoutubeChatError::Other(format!("{endpoint} sent invalid json: {err}")))
}

/// The shortest prefix of `text` that is at most `max` bytes and does not
/// split a UTF-8 character.
fn truncate_utf8(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Find the JSON object assigned to `ytInitialData` in a page's HTML.
/// YouTube embeds it two ways (`var ytInitialData = {...};</script>` and
/// `window["ytInitialData"] = {...};</script>`); both are matched by
/// scanning from every occurrence of the key to a balanced object.
pub(crate) fn extract_initial_data(html: &str) -> Option<Value> {
    let mut search_from = 0usize;
    while let Some(offset) = html[search_from..].find("ytInitialData") {
        let at = search_from + offset + "ytInitialData".len();
        search_from = at;
        if let Some(start) = html[at..].find(['=', ':']) {
            let after = at + start + 1;
            if let Some(object) = extract_balanced_object(html, after)
                && let Ok(value) = serde_json::from_str::<Value>(object)
            {
                return Some(value);
            }
        }
    }
    None
}

/// The `"visitorData"` string from a page's embedded config, if present.
pub(crate) fn extract_visitor_data(html: &str) -> Option<String> {
    let marker = "\"visitorData\":\"";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let value = &rest[..end];
    if value.is_empty() {
        return None;
    }
    Some(value.to_owned())
}

/// The balanced `{...}` object whose opening brace is the first `{` at or
/// after `from`, or `None` when the braces never close. String contents are
/// skipped so braces inside strings do not shift the depth.
fn extract_balanced_object(text: &str, from: usize) -> Option<&str> {
    let open = text[from..].find('{')? + from;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in text.as_bytes()[open..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[open..open + index + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_both_yt_initial_data_forms() {
        let page_a = r#"<script>var ytInitialData = {"a":{"b":"}"}};</script>"#;
        let page_b = r#"<script>window["ytInitialData"] = {"c":[1,2]};</script>"#;
        let bad = r#"<html>no data here</html>"#;
        let value_a = extract_initial_data(page_a).expect("form a parses");
        assert_eq!(value_a["a"]["b"], "}");
        let value_b = extract_initial_data(page_b).expect("form b parses");
        assert_eq!(value_b["c"][1], 2);
        assert!(extract_initial_data(bad).is_none());
    }

    #[test]
    fn extracts_visitor_data_and_truncates() {
        let page = r#""visitorData":"CgtXYs3Y==","x":"y""#;
        assert_eq!(extract_visitor_data(page).as_deref(), Some("CgtXYs3Y=="));
        assert!(extract_visitor_data(r#""visitorData":"""#).is_none());
        assert_eq!(truncate_utf8("héllo", 3), "hé");
    }
}
