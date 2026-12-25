//! The browser the desktop WEB client presents itself as (rustpiped patch
//! 21: browser-like WEB requests).
//!
//! A real browser's Innertube requests carry its user agent, its client
//! hints and a context that describes its window. Renard's session keeper
//! runs a real Chromium and states its values here
//! ([`set_browser_profile`]); without one the values of a desktop Chrome
//! captured on 2026-12-24 are used. Every desktop WEB request (and the WEB
//! SABR session it feeds) presents the same browser.

use std::sync::{Arc, RwLock};

use serde::Serialize;

/// What a desktop browser reveals about itself to YouTube.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserProfile {
    /// `User-Agent` (and `context.client.userAgent`).
    pub user_agent: String,
    /// Brand and major version pairs (`Sec-CH-UA`).
    pub brands: Vec<(String, String)>,
    /// Brand and full version pairs (`Sec-CH-UA-Full-Version-List`).
    pub full_version_list: Vec<(String, String)>,
    /// The browser's full version (`Sec-CH-UA-Full-Version`).
    pub full_version: String,
    /// `Sec-CH-UA-Platform`, e.g. `Linux`.
    pub platform: String,
    /// `Sec-CH-UA-Platform-Version` (empty on Linux).
    pub platform_version: String,
    /// `Sec-CH-UA-Arch`, e.g. `x86`.
    pub architecture: String,
    /// `Sec-CH-UA-Bitness`, e.g. `64`.
    pub bitness: String,
    /// `Sec-CH-UA-Model` (empty on desktops).
    pub model: String,
    /// `Sec-CH-UA-Mobile`.
    pub mobile: bool,
    /// `Sec-CH-UA-WoW64`.
    pub wow64: bool,
    /// `Sec-CH-UA-Form-Factors`, e.g. `Desktop`.
    pub form_factors: Vec<String>,
    /// `navigator.deviceMemory` in GB (`Device-Memory`).
    pub device_memory_gb: u32,
    /// `devicePixelRatio` (`Sec-CH-DPR`).
    pub pixel_ratio: f64,
    /// The window's inner width in CSS pixels (`Sec-CH-Viewport-Width`).
    pub window_width: u32,
    /// The window's inner height in CSS pixels.
    pub window_height: u32,
    /// IANA time zone name.
    pub time_zone: String,
    /// Minutes east of UTC, now.
    pub utc_offset_minutes: i16,
    /// `Accept-Language`.
    pub accept_language: String,
}

impl Default for BrowserProfile {
    /// Chrome 159 on desktop Linux (capture 2026-12-24); UTC, as a server
    /// without a keeper has no better zone to state.
    fn default() -> Self {
        let pair = |brand: &str, version: &str| (brand.to_owned(), version.to_owned());
        Self {
            user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                         Chrome/159.0.0.0 Safari/537.36"
                .to_owned(),
            brands: vec![pair("Chromium", "159"), pair("Not/A)Brand", "8")],
            full_version_list: vec![
                pair("Chromium", "159.0.8154.58"),
                pair("Not/A)Brand", "8.0.0.0"),
            ],
            full_version: "159.0.8154.58".to_owned(),
            platform: "Linux".to_owned(),
            platform_version: String::new(),
            architecture: "x86".to_owned(),
            bitness: "64".to_owned(),
            model: String::new(),
            mobile: false,
            wow64: false,
            form_factors: vec!["Desktop".to_owned()],
            device_memory_gb: 32,
            pixel_ratio: 1.5,
            window_width: 1233,
            window_height: 1291,
            time_zone: "UTC".to_owned(),
            utc_offset_minutes: 0,
            accept_language: "en-US,en;q=0.9".to_owned(),
        }
    }
}

/// The `Accept` header of a browser's page loads, sent in the context.
const ACCEPT_HEADER: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,\
                             image/avif,image/webp,image/apng,*/*;q=0.8,\
                             application/signed-exchange;v=b3;q=0.7";

static PROFILE: RwLock<Option<Arc<BrowserProfile>>> = RwLock::new(None);

/// The browser desktop WEB requests present now.
pub fn browser_profile() -> Arc<BrowserProfile> {
    let stated = PROFILE.read().map(|p| p.clone()).unwrap_or_default();
    stated.unwrap_or_else(|| Arc::new(BrowserProfile::default()))
}

/// States the browser desktop WEB requests present from now on.
pub fn set_browser_profile(profile: BrowserProfile) {
    if let Ok(mut slot) = PROFILE.write() {
        *slot = Some(Arc::new(profile));
    }
}

/// A structured header list (`"Brand";v="1", "Other";v="2"`).
fn brand_list(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(brand, version)| format!("\"{brand}\";v=\"{version}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn quoted(value: &str) -> String {
    format!("\"{value}\"")
}

fn boolean(value: bool) -> String {
    if value { "?1" } else { "?0" }.to_owned()
}

impl BrowserProfile {
    /// The client hints every request to YouTube's hosts carries
    /// (`Sec-CH-UA*`), in the browser's order.
    pub fn client_hints(&self) -> Vec<(&'static str, String)> {
        vec![
            ("sec-ch-ua", brand_list(&self.brands)),
            ("sec-ch-ua-arch", quoted(&self.architecture)),
            ("sec-ch-ua-bitness", quoted(&self.bitness)),
            (
                "sec-ch-ua-form-factors",
                self.form_factors
                    .iter()
                    .map(|f| quoted(f))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            ("sec-ch-ua-full-version", quoted(&self.full_version)),
            (
                "sec-ch-ua-full-version-list",
                brand_list(&self.full_version_list),
            ),
            ("sec-ch-ua-mobile", boolean(self.mobile)),
            ("sec-ch-ua-model", quoted(&self.model)),
            ("sec-ch-ua-platform", quoted(&self.platform)),
            ("sec-ch-ua-platform-version", quoted(&self.platform_version)),
            ("sec-ch-ua-wow64", boolean(self.wow64)),
        ]
    }

    /// The `Sec-CH-DPR` value (`1`, `1.5`).
    pub fn pixel_ratio_text(&self) -> String {
        self.pixel_ratio.to_string()
    }

    /// The browser's version as its user agent states it (`159.0.0.0`).
    pub fn ua_version(&self) -> &str {
        self.user_agent
            .split_once("Chrome/")
            .and_then(|(_, rest)| rest.split(' ').next())
            .unwrap_or_default()
    }
}

/// `context.client` of a desktop WEB request, in the browser's field order.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BrowserClientInfo<'a> {
    pub hl: crate::param::Language,
    pub gl: crate::param::Country,
    pub device_make: &'a str,
    pub device_model: &'a str,
    pub visitor_data: &'a str,
    pub user_agent: String,
    pub client_name: &'a str,
    pub client_version: std::borrow::Cow<'a, str>,
    pub os_name: &'a str,
    pub os_version: &'a str,
    pub original_url: String,
    pub screen_pixel_density: u32,
    pub platform: &'a str,
    pub client_form_factor: &'a str,
    pub window_width_points: u32,
    pub screen_density_float: f64,
    pub user_interface_theme: &'a str,
    pub time_zone: String,
    pub browser_name: &'a str,
    pub browser_version: String,
    pub memory_total_kbytes: String,
    pub accept_header: &'a str,
    pub screen_width_points: u32,
    pub screen_height_points: u32,
    pub utc_offset_minutes: i16,
    pub application_state: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_screen: Option<&'a str>,
    pub main_app_web_info: MainAppWebInfo,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MainAppWebInfo {
    pub graft_url: String,
    pub web_display_mode: &'static str,
    pub is_web_native_share_available: bool,
}

impl<'a> BrowserClientInfo<'a> {
    /// The context of `profile` for a request made from `page` (a path:
    /// `/` or `/watch?v=…`).
    pub(crate) fn new(
        profile: &BrowserProfile,
        page: &str,
        client_version: std::borrow::Cow<'a, str>,
        visitor_data: &'a str,
        hl: crate::param::Language,
        gl: crate::param::Country,
    ) -> Self {
        let watch = page.starts_with("/watch");
        Self {
            hl,
            gl,
            device_make: "",
            device_model: "",
            visitor_data,
            user_agent: format!("{},gzip(gfe)", profile.user_agent),
            client_name: "WEB",
            client_version,
            os_name: "X11",
            os_version: "",
            original_url: format!("https://www.youtube.com{page}"),
            screen_pixel_density: profile.pixel_ratio.round().max(1.0) as u32,
            platform: "DESKTOP",
            client_form_factor: "UNKNOWN_FORM_FACTOR",
            window_width_points: profile.window_width,
            screen_density_float: profile.pixel_ratio,
            user_interface_theme: "USER_INTERFACE_THEME_LIGHT",
            time_zone: profile.time_zone.clone(),
            browser_name: "Chrome",
            browser_version: profile.ua_version().to_owned(),
            memory_total_kbytes: (u64::from(profile.device_memory_gb) * 1_000_000).to_string(),
            accept_header: ACCEPT_HEADER,
            screen_width_points: profile.window_width,
            screen_height_points: profile.window_height,
            utc_offset_minutes: profile.utc_offset_minutes,
            application_state: "ACTIVE",
            client_screen: watch.then_some("WATCH"),
            main_app_web_info: MainAppWebInfo {
                graft_url: page.to_owned(),
                web_display_mode: "WEB_DISPLAY_MODE_BROWSER",
                is_web_native_share_available: false,
            },
        }
    }
}

/// The signed-in browser's `Authorization` header: one hash per API
/// session cookie present (`SAPISID`, `__Secure-1PAPISID`,
/// `__Secure-3PAPISID`), each `{time}_{sha1}`. With the login's user id
/// (the first part of its datasync ID) the hash covers it and ends in
/// `_u`, as the browser's does (verified against capture 2026-12-24).
pub(crate) fn authorization(cookie: &str, user_id: Option<&str>, now: i64) -> Option<String> {
    use sha1::{Digest, Sha1};
    const SCHEMES: [(&str, &str); 3] = [
        ("SAPISID", "SAPISIDHASH"),
        ("__Secure-1PAPISID", "SAPISID1PHASH"),
        ("__Secure-3PAPISID", "SAPISID3PHASH"),
    ];
    let jar: Vec<(&str, &str)> = cookie
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .collect();
    let hashes: Vec<String> = SCHEMES
        .iter()
        .filter_map(|(name, scheme)| {
            let secret = jar.iter().find(|(key, _)| key == name)?.1;
            let input = match user_id {
                Some(id) => format!("{id} {now} {secret} https://www.youtube.com"),
                None => format!("{now} {secret} https://www.youtube.com"),
            };
            let hash = data_encoding::HEXLOWER.encode(&Sha1::digest(input.as_bytes()));
            let suffix = if user_id.is_some() { "_u" } else { "" };
            Some(format!("{scheme} {now}_{hash}{suffix}"))
        })
        .collect();
    (!hashes.is_empty()).then(|| hashes.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_covers_the_user_id_and_every_api_cookie() {
        let cookie = "SAPISID=aaa; SID=bbb; __Secure-3PAPISID=ccc";
        assert_eq!(
            authorization(cookie, Some("u1"), 1_700_000_000).as_deref(),
            Some(
                "SAPISIDHASH 1700000000_60cb639fb40b5b032e61b8e632fcc2204e8eab72_u \
                 SAPISID3PHASH 1700000000_3d246feaf410e00b24a7740ec2b3769ca97b48c9_u"
            )
        );
        assert_eq!(
            authorization(cookie, None, 1_700_000_000).as_deref(),
            Some(
                "SAPISIDHASH 1700000000_5e2791522fddfcd797c720fc84b3f2fa6e4fa1b7 \
                 SAPISID3PHASH 1700000000_14fb8e3bd6441a191698cb3db487271856f016c4"
            )
        );
        assert_eq!(authorization("SID=bbb", Some("u1"), 1), None);
    }

    /// The capture's `context.client` keys without the page's own values
    /// (remoteHost, configInfo, deviceExperimentId, rolloutToken).
    #[test]
    fn the_watch_context_keeps_the_browsers_field_order() {
        let client = BrowserClientInfo::new(
            &BrowserProfile::default(),
            "/watch?v=x",
            "2.0".into(),
            "visitor",
            crate::param::Language::En,
            crate::param::Country::Us,
        );
        let json = serde_json::to_string(&client).unwrap();
        let expected = [
            "hl", "gl", "deviceMake", "deviceModel", "visitorData", "userAgent",
            "clientName", "clientVersion", "osName", "osVersion", "originalUrl",
            "screenPixelDensity", "platform", "clientFormFactor", "windowWidthPoints",
            "screenDensityFloat", "userInterfaceTheme", "timeZone", "browserName",
            "browserVersion", "memoryTotalKbytes", "acceptHeader", "screenWidthPoints",
            "screenHeightPoints", "utcOffsetMinutes", "applicationState", "clientScreen",
            "mainAppWebInfo",
        ];
        let mut at = 0;
        for key in expected {
            let found = json[at..]
                .find(&format!("\"{key}\":"))
                .unwrap_or_else(|| panic!("{key} missing or out of order in {json}"));
            at += found;
        }
        assert!(json.contains("\"originalUrl\":\"https://www.youtube.com/watch?v=x\""));
        assert!(json.contains("\"browserVersion\":\"159.0.0.0\""));
        assert!(json.contains("\"screenPixelDensity\":2,"));
        assert!(json.contains("Safari/537.36,gzip(gfe)\""));
    }
}
