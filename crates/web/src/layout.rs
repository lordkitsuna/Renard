//! The page shell every web page renders into.

use maud::{DOCTYPE, Markup, html};

use api::WebSession;

/// The signed-in user's data as shown in the site header.
#[derive(Debug, Clone)]
pub struct SessionView {
    /// The username.
    pub username: String,
    /// The CSRF token of the logout form.
    pub csrf: String,
}

impl SessionView {
    /// Projects the fields of an extracted [`WebSession`] into the view data.
    pub fn from_session(session: &WebSession) -> SessionView {
        SessionView {
            username: session.username.clone(),
            csrf: session.csrf.clone(),
        }
    }
}

/// The full page shell: the doctype, the head with the embedded stylesheet
/// and the vendored htmx, the site header with the navigation and the
/// search form, and the given `body` inside `<main id="content">`.
/// Signed-in users see their name and the logout form in the header.
/// `search_q` is the query pre-filled into the header search form.
pub fn layout(title: &str, session: Option<&SessionView>, search_q: &str, body: Markup) -> Markup {
    let nav = match session {
        Some(view) => {
            html! {
                a href="/ui/feed" { "Feed" }
                a href="/ui/subscriptions" { "Subscriptions" }
                a href="/ui/playlists" { "Playlists" }
                a href="/ui/settings" { "Settings" }
                span class="nav-user" { (view.username) }
                form class="logout-form" method="post" action="/ui/logout" hx-boost="false" {
                    input type="hidden" name="csrf" value=(view.csrf) ;
                    button type="submit" { "Log out" }
                }
            }
        }
        None => {
            html! {
                a href="/ui/login" { "Sign in" }
            }
        }
    };
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8" ;
                meta name="viewport" content="width=device-width, initial-scale=1" ;
                meta name="color-scheme" content="dark light" ;
                link rel="stylesheet"
                    href=(format!(
                        "/ui/static/app.css?v={}",
                        crate::assets::css_hash()
                    )) ;
                meta name="htmx-config"
                    content=r#"{"allowEval":false,"allowScriptTags":false,"includeIndicatorStyles":false,"historyCacheSize":0}"# ;
                script src=(format!(
                    "/ui/static/htmx.min.js?v={}",
                    crate::assets::htmx_hash()
                )) defer { }
                script src=(format!(
                    "/ui/static/ui.js?v={}",
                    crate::assets::ui_hash()
                )) defer { }
                title { (title) }
            }
            body hx-boost="true" {
                a class="skip-link" href="#content" { "Skip to content" }
                header class="site-header" {
                    a class="site-name" href="/ui/" { "rustpiped" }
                    form class="site-search" method="get" action="/ui/search" {
                        label class="visually-hidden" for="site-search" { "Search" }
                        input id="site-search" type="search" name="q"
                            value=(search_q) placeholder="Search" ;
                        button type="submit" { "Search" }
                    }
                    nav {
                        a href="/ui/" { "Home" }
                        (nav)
                    }
                }
                main id="content" {
                    (body)
                }
                /* Persistent mini-player: kept on every page by hx-preserve;
                   player.js moves a playing video into it on boosted nav. */
                div id="mini-player" class="mini-player" hx-preserve="true" hidden { }
            }
        }
    }
}
