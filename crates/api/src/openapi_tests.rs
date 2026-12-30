//! `docs/openapi.json` against the code (decisions-e): every `/x/` route
//! the api crate registers is documented, every documented `/x/` path
//! names the `/config` extension that advertises it, and the document's
//! list of extension names is the server's.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::OPENAPI_JSON;
use crate::extensions::{extension_names, with_twitch_session, with_youtube_cookies};

/// Every extension name the server can list, in any configuration.
fn all_extension_names() -> Vec<&'static str> {
    with_twitch_session(
        with_youtube_cookies(extension_names(true, true, true), true),
        true,
    )
}

/// The `/x/` paths that are no extension: the document itself, and the
/// admin overview, which answers 404 to everyone but an admin.
const NOT_EXTENSIONS: [&str; 2] = ["/x/openapi.json", "/x/admin/overview"];

fn document() -> serde_json::Value {
    serde_json::from_str(OPENAPI_JSON).expect("docs/openapi.json parses")
}

/// `path` with every `{param}` as `{}` and a playlist or manifest suffix
/// after a parameter dropped (the routes capture it in the parameter).
fn normalized(path: &str) -> String {
    let mut out = String::new();
    let mut in_param = false;
    for c in path.chars() {
        match c {
            '{' => {
                in_param = true;
                out.push_str("{}");
            }
            '}' => in_param = false,
            _ if !in_param => out.push(c),
            _ => {}
        }
    }
    for suffix in [".m3u8", ".mpd"] {
        if let Some(stripped) = out.strip_suffix(suffix)
            && stripped.ends_with("{}")
        {
            return stripped.to_owned();
        }
    }
    out
}

/// The string literals right after `.route(` in `text` that start with
/// `/x/`.
fn x_route_literals(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices(".route(") {
        let rest = text[at + ".route(".len()..].trim_start();
        let Some(literal) = rest.strip_prefix('"') else {
            continue;
        };
        let Some(end) = literal.find('"') else {
            continue;
        };
        if literal[..end].starts_with("/x/") {
            found.push(literal[..end].to_owned());
        }
    }
    found
}

/// Every `/x/` route literal in the `.rs` files under `dir`, tests left out.
fn routes_under(dir: &Path, into: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).expect("the source folder reads") {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            routes_under(&path, into);
            continue;
        }
        let name = path.to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
            continue;
        }
        let text = fs::read_to_string(&path).expect("a source file reads");
        into.extend(x_route_literals(&text));
    }
}

#[test]
fn normalizing_matches_route_and_document_forms() {
    assert_eq!(normalized("/x/dash/{video_id}"), "/x/dash/{}");
    assert_eq!(normalized("/x/dash/{videoId}.mpd"), "/x/dash/{}");
    assert_eq!(normalized("/x/hls/{videoId}/{itag}.m3u8"), "/x/hls/{}/{}");
    assert_eq!(normalized("/x/openapi.json"), "/x/openapi.json");
    assert_eq!(
        x_route_literals(".route(\n  \"/x/a/{id}\",\n get(f)).route(\"/feed\", g).route(PATH, h)"),
        vec!["/x/a/{id}".to_owned()],
        "only /x/ literals"
    );
}

#[test]
fn every_x_route_is_documented() {
    let mut routes = BTreeSet::new();
    routes_under(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut routes,
    );
    assert!(routes.len() > 30, "the scan finds the routes: {routes:?}");
    let doc = document();
    let documented: BTreeSet<String> = doc["paths"]
        .as_object()
        .expect("paths")
        .keys()
        .map(|path| normalized(path))
        .collect();
    let missing: Vec<&String> = routes
        .iter()
        .filter(|route| !documented.contains(&normalized(route)))
        .collect();
    assert!(
        missing.is_empty(),
        "routes missing from docs/openapi.json: {missing:?}"
    );
}

#[test]
fn every_x_path_names_its_extension() {
    let names: BTreeSet<&str> = all_extension_names().into_iter().collect();
    let doc = document();
    for (path, item) in doc["paths"].as_object().expect("paths") {
        if !path.starts_with("/x/") {
            continue;
        }
        let extension = item.get("x-extension").and_then(|name| name.as_str());
        if NOT_EXTENSIONS.contains(&path.as_str()) {
            assert!(extension.is_none(), "{path} is no extension");
            continue;
        }
        let extension = extension.unwrap_or_else(|| panic!("{path} has an x-extension"));
        assert!(
            names.contains(extension),
            "{path}: {extension} is an extension name of /config"
        );
    }
}

#[test]
fn the_documented_extension_names_are_the_servers() {
    let doc = document();
    let listed: Vec<&str> =
        doc["paths"]["/config"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
            ["properties"]["extensions"]["items"]["enum"]
            .as_array()
            .expect("the extensions enum")
            .iter()
            .map(|name| name.as_str().expect("a name"))
            .collect();
    assert_eq!(listed, all_extension_names(), "same names, same order");
}
