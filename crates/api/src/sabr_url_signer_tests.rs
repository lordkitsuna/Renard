use super::*;
use crate::dash_manifest::xml_escape;
use crate::sabr_proxy::{INIT_SEGMENT_URL, sabr_media_path, sabr_public_path};

/// The URL as `signed_sabr_url` built it before decisions-f2.
fn reference(
    proxy_base: &str,
    sid: &str,
    itag: i32,
    last_modified: u64,
    media: &str,
    hash_secret: Option<&str>,
    now_secs: u64,
) -> String {
    let rel_path = sabr_media_path(sid, itag, last_modified, media);
    let public_path = sabr_public_path(sid, itag, last_modified, media);
    let expire = now_secs + SABR_URL_TTL_SECS;
    let query = match hash_secret {
        Some(secret) => {
            let pairs = vec![("expire".to_string(), expire.to_string())];
            let qhash = proxy::query_hash(&pairs, &public_path, secret);
            format!("expire={expire}&qhash={qhash}")
        }
        None => format!("expire={expire}"),
    };
    format!("{proxy_base}{rel_path}?{query}")
}

#[test]
fn every_url_matches_the_old_recipe() {
    let bases = [
        "https://example.com/proxy",
        "/proxy",
        "https://example.com/a&b\"c'<d>/proxy",
    ];
    let sids = ["sid0123", "a-b_c.d", "sid/range/x"];
    let media = [
        INIT_SEGMENT_URL.to_owned(),
        "0".to_owned(),
        "1".to_owned(),
        "1499".to_owned(),
        i64::MAX.to_string(),
        "odd&<media>".to_owned(),
        "range/1".to_owned(),
    ];
    for base in bases {
        for sid in sids {
            for secret in [Some("secret"), Some("s&<>"), None] {
                let mut signer = SabrUrlSigner::new(base, sid, secret, 1_700_000_000);
                for (itag, last_modified) in [(137, 1_700_u64), (-1, 0), (i32::MAX, u64::MAX)] {
                    for media in &media {
                        let expected =
                            reference(base, sid, itag, last_modified, media, secret, 1_700_000_000);
                        let mut plain = String::from("<kept>");
                        signer.push_url(itag, last_modified, media, &mut plain);
                        assert_eq!(
                            plain,
                            format!("<kept>{expected}"),
                            "base {base}, sid {sid}, media {media}"
                        );
                        let mut xml = String::new();
                        signer.push_url_xml(itag, last_modified, media, &mut xml);
                        assert_eq!(
                            xml,
                            xml_escape(&expected),
                            "escaped: base {base}, sid {sid}, media {media}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_sequence_number_signs_like_its_decimal_text() {
    let mut signer = SabrUrlSigner::new("/proxy", "sid", Some("secret"), 0);
    let mut number = String::new();
    signer.push_url_xml(140, 1_600, 42_i64, &mut number);
    let mut text = String::new();
    signer.push_url_xml(140, 1_600, "42", &mut text);
    assert_eq!(number, text, "the media is written as its decimal text");
}
