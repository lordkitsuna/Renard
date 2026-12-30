//! The redirect policy of Renard's Twitch HTTP clients: a redirect is
//! followed only to an `https` URL on one of Twitch's hosts, so a Twitch
//! answer cannot send a request (with its tokens) anywhere else.

use reqwest::redirect::Attempt;
use reqwest::redirect::Policy;
use url::Host;
use url::Url;

/// The hosts (and their subdomains) a Twitch request may be redirected to.
const TWITCH_HOSTS: [&str; 4] = ["ttvnw.net", "jtvnw.net", "twitch.tv", "cloudfront.net"];

/// The most redirects one request follows (reqwest's default limit).
const MAX_REDIRECTS: usize = 10;

/// The redirect policy for Twitch clients: follows up to
/// [`MAX_REDIRECTS`] redirects to [`is_twitch_url`] targets, or that
/// [`stays_on_host`] (the same client fetches the BTTV, FFZ
/// and 7TV emote APIs), and stops at any other (the caller then sees the
/// 3xx answer).
pub(crate) fn twitch_redirect_policy() -> Policy {
    Policy::custom(|attempt: Attempt<'_>| {
        // `previous` holds the original URL too.
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if is_twitch_url(attempt.url())
            || attempt
                .previous()
                .last()
                .is_some_and(|from| stays_on_host(from, attempt.url()))
        {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// Whether `url` is an `https` URL whose host is one of [`TWITCH_HOSTS`]
/// or a subdomain of one (matched on a dot boundary, so `eviltwitch.tv`
/// is not `twitch.tv`).
pub(crate) fn is_twitch_url(url: &Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(Host::Domain(host)) = url.host() else {
        return false;
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    TWITCH_HOSTS.iter().any(|allowed| {
        host == *allowed
            || host
                .strip_suffix(allowed)
                .is_some_and(|prefix| prefix.len() > 1 && prefix.ends_with('.'))
    })
}

/// Whether a redirect from `from` to `to` is `https` on the same host:
/// it reaches nobody the request was not already sent to.
pub(crate) fn stays_on_host(from: &Url, to: &Url) -> bool {
    to.scheme() == "https" && to.host().is_some() && to.host() == from.host()
}

#[cfg(test)]
#[path = "redirect_tests.rs"]
mod redirect_tests;
