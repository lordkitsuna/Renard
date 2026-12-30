//! Signing many SABR segment URLs of one stream at once (decisions-f2).
//!
//! A long video's SABR manifest carries some 30,000 signed URLs. Each used
//! to build its paths twice, a pair list, the decoded and sorted pair set,
//! the hash and the query, each in its own allocation, and was then
//! escaped into one more. Every URL of one manifest shares its base, its
//! `expire` and the path up to the format, so [`SabrUrlSigner`] prepares
//! all of that once (escaped and unescaped, and the hash state over the
//! shared input, [`proxy::PrefixedQueryHash`]) and writes each URL
//! straight into the caller's buffer. The URLs are byte-identical to the
//! ones [`crate::sabr_proxy::signed_sabr_url`] describes.

use std::fmt::Display;

use crate::dash_manifest::push_xml_escaped;
use crate::sabr_proxy::{SABR_URL_TTL_SECS, sabr_public_stream_path, sabr_stream_path};

/// Writes the signed URLs of one stream's segments.
pub struct SabrUrlSigner {
    /// `{proxy base}/sabr/{sid}/`, before each URL's `{format}/{media}`.
    base: String,
    /// [`Self::base`], XML-escaped.
    base_xml: String,
    /// The decimal `expire` every URL carries.
    expire: String,
    /// The hash state over `expire` and the public path up to the format,
    /// when a hash secret is configured.
    hash: Option<proxy::PrefixedQueryHash>,
    /// Scratch for one URL's `{itag}_{last_modified}/{media}`.
    tail: String,
}

/// How a URL is written.
#[derive(Clone, Copy)]
enum Text {
    /// As it is.
    Plain,
    /// XML-escaped, for an attribute.
    Xml,
}

impl SabrUrlSigner {
    /// The signer for stream `sid`'s URLs under `proxy_base`, valid for
    /// [`SABR_URL_TTL_SECS`] from `now_secs`; `qhash` only with a secret.
    #[must_use]
    pub fn new(proxy_base: &str, sid: &str, hash_secret: Option<&str>, now_secs: u64) -> Self {
        let base = format!("{proxy_base}{}", sabr_stream_path(sid));
        let mut base_xml = String::with_capacity(base.len() + 16);
        push_xml_escaped(&mut base_xml, &base);
        let expire = (now_secs + SABR_URL_TTL_SECS).to_string();
        let hash = hash_secret.map(|secret| {
            proxy::PrefixedQueryHash::new(
                &[("expire".to_owned(), expire.clone())],
                &sabr_public_stream_path(sid),
                secret,
            )
        });
        Self {
            base,
            base_xml,
            expire,
            hash,
            tail: String::with_capacity(48),
        }
    }

    /// About how many bytes one escaped URL takes, for sizing a buffer.
    #[must_use]
    pub fn xml_url_len(&self) -> usize {
        // Format, media, `?expire=…&amp;qhash=` and the hash.
        self.base_xml.len() + self.expire.len() + 80
    }

    /// Appends the URL of `media` (a sequence number or
    /// [`crate::sabr_proxy::INIT_SEGMENT_URL`]) of the format
    /// (`itag`, `last_modified`) to `out`.
    pub fn push_url(
        &mut self,
        itag: i32,
        last_modified: u64,
        media: impl Display,
        out: &mut String,
    ) {
        self.push(itag, last_modified, media, Text::Plain, out);
    }

    /// [`Self::push_url`], XML-escaped (for a manifest attribute).
    pub fn push_url_xml(
        &mut self,
        itag: i32,
        last_modified: u64,
        media: impl Display,
        out: &mut String,
    ) {
        self.push(itag, last_modified, media, Text::Xml, out);
    }

    fn push(
        &mut self,
        itag: i32,
        last_modified: u64,
        media: impl Display,
        text: Text,
        out: &mut String,
    ) {
        use std::fmt::Write;

        self.tail.clear();
        // Writing into a String cannot fail.
        let _ = write!(self.tail, "{itag}_{last_modified}/{media}");
        match text {
            Text::Plain => {
                out.push_str(&self.base);
                out.push_str(&self.tail);
            }
            Text::Xml => {
                out.push_str(&self.base_xml);
                push_xml_escaped(out, &self.tail);
            }
        }
        out.push_str("?expire=");
        out.push_str(&self.expire);
        if let Some(hash) = &self.hash {
            out.push_str(match text {
                Text::Plain => "&qhash=",
                Text::Xml => "&amp;qhash=",
            });
            hash.push_hash(&self.tail, out);
        }
    }
}

#[cfg(test)]
#[path = "sabr_url_signer_tests.rs"]
mod sabr_url_signer_tests;
