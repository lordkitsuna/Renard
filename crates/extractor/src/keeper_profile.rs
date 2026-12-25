//! The keeper's browser as YouTube sees it: read from the youtube.com page
//! the keeper holds, then presented by every desktop WEB request (its
//! player requests and SABR sessions), so the account's renewals and its
//! playback come from one browser.

use rustypipe::client::BrowserProfile;
use serde_json::{Value, json};

use crate::attestor::Cdp;

/// What the page states about its browser. Client hints need a secure
/// page (youtube.com); `null` before the page got there.
const PROFILE_EXPRESSION: &str = r"(async () => {
  const d = navigator.userAgentData;
  if (!d || location.protocol !== 'https:') return null;
  const h = await d.getHighEntropyValues(['architecture', 'bitness', 'formFactors',
    'fullVersionList', 'model', 'platformVersion', 'uaFullVersion', 'wow64']);
  return {
    ua: navigator.userAgent, brands: d.brands, fullVersionList: h.fullVersionList,
    fullVersion: h.uaFullVersion, platform: d.platform, platformVersion: h.platformVersion,
    architecture: h.architecture, bitness: h.bitness, model: h.model, mobile: d.mobile,
    wow64: !!h.wow64, formFactors: h.formFactors || [], memory: navigator.deviceMemory || 0,
    dpr: devicePixelRatio, width: innerWidth, height: innerHeight,
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    offset: -new Date().getTimezoneOffset(), languages: navigator.languages,
  };
})()";

/// The profile of the page of `context_id`'s first tab; `None` when the
/// page is not on youtube.com yet or the browser does not answer.
pub(crate) async fn read_profile(cdp: &mut Cdp, context_id: &str) -> Option<BrowserProfile> {
    let targets = cdp.call(None, "Target.getTargets", json!({})).await.ok()?;
    let target_id = targets["targetInfos"]
        .as_array()?
        .iter()
        .find(|t| t["browserContextId"] == context_id && t["type"] == "page")?["targetId"]
        .as_str()?
        .to_owned();
    let attached = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({ "targetId": target_id, "flatten": true }),
        )
        .await
        .ok()?;
    let session = attached["sessionId"].as_str()?.to_owned();
    let evaluated = cdp
        .call(
            Some(&session),
            "Runtime.evaluate",
            json!({ "expression": PROFILE_EXPRESSION, "awaitPromise": true, "returnByValue": true }),
        )
        .await;
    let _ = cdp
        .call(
            None,
            "Target.detachFromTarget",
            json!({ "sessionId": session }),
        )
        .await;
    cdp.drop_events();
    profile_from_page(&evaluated.ok()?["result"]["value"])
}

/// A profile from [`PROFILE_EXPRESSION`]'s answer. A headless browser's
/// marker is dropped (the page shows a normal Chrome). Missing values keep
/// the default profile's.
#[must_use]
pub fn profile_from_page(page: &Value) -> Option<BrowserProfile> {
    let user_agent = crate::attestor::normal_user_agent(page["ua"].as_str()?);
    let text = |key: &str| page[key].as_str().map(str::to_owned);
    let fallback = BrowserProfile::default();
    Some(BrowserProfile {
        user_agent,
        brands: brand_pairs(&page["brands"]).unwrap_or(fallback.brands),
        full_version_list: brand_pairs(&page["fullVersionList"])
            .unwrap_or(fallback.full_version_list),
        full_version: text("fullVersion").unwrap_or(fallback.full_version),
        platform: text("platform").unwrap_or(fallback.platform),
        platform_version: text("platformVersion").unwrap_or(fallback.platform_version),
        architecture: text("architecture").unwrap_or(fallback.architecture),
        bitness: text("bitness").unwrap_or(fallback.bitness),
        model: text("model").unwrap_or(fallback.model),
        mobile: page["mobile"].as_bool().unwrap_or(fallback.mobile),
        wow64: page["wow64"].as_bool().unwrap_or(fallback.wow64),
        form_factors: page["formFactors"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(|f| f.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .filter(|all| !all.is_empty())
            .unwrap_or(fallback.form_factors),
        device_memory_gb: dimension(&page["memory"])
            .filter(|gb| *gb >= 1)
            .unwrap_or(fallback.device_memory_gb),
        pixel_ratio: page["dpr"].as_f64().unwrap_or(fallback.pixel_ratio),
        window_width: dimension(&page["width"]).unwrap_or(fallback.window_width),
        window_height: dimension(&page["height"]).unwrap_or(fallback.window_height),
        time_zone: text("zone").unwrap_or(fallback.time_zone),
        utc_offset_minutes: page["offset"]
            .as_i64()
            .and_then(|minutes| i16::try_from(minutes).ok())
            .unwrap_or(fallback.utc_offset_minutes),
        accept_language: page["languages"]
            .as_array()
            .map(|all| accept_language(all.iter().filter_map(Value::as_str)))
            .filter(|header| !header.is_empty())
            .unwrap_or(fallback.accept_language),
    })
}

fn dimension(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// `[{brand, version}]` as pairs; a headless browser's brand reads as
/// Chromium.
fn brand_pairs(list: &Value) -> Option<Vec<(String, String)>> {
    let pairs: Vec<(String, String)> = list
        .as_array()?
        .iter()
        .filter_map(|entry| {
            let brand = entry["brand"]
                .as_str()?
                .replace("HeadlessChrome", "Chromium");
            Some((brand, entry["version"].as_str()?.to_owned()))
        })
        .collect();
    (!pairs.is_empty()).then_some(pairs)
}

/// Chrome's `Accept-Language` from `navigator.languages`: the first as is,
/// then each with a quality one tenth lower (`en-US,en;q=0.9`).
#[must_use]
pub fn accept_language<'a>(languages: impl Iterator<Item = &'a str>) -> String {
    languages
        .take(10)
        .enumerate()
        .map(|(n, language)| match n {
            0 => language.to_owned(),
            n => format!("{language};q=0.{}", 10 - n),
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
#[path = "keeper_profile_tests.rs"]
mod keeper_profile_tests;
