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

/// The full page shell: the doctype, the head with the embedded stylesheet,
/// the site header with the navigation, and the given `body` inside
/// `<main id="content">`. Signed-in users see their name and the logout
/// form in the header.
pub fn layout(title: &str, session: Option<&SessionView>, body: Markup) -> Markup {
    let nav = match session {
        Some(view) => {
            html! {
                span class="nav-user" { (view.username) }
                form class="logout-form" method="post" action="/ui/logout" {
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
                title { (title) }
            }
            body {
                a class="skip-link" href="#content" { "Skip to content" }
                header class="site-header" {
                    a class="site-name" href="/ui/" { "rustpiped" }
                    nav {
                        a href="/ui/" { "Home" }
                        (nav)
                    }
                }
                main id="content" {
                    (body)
                }
            }
        }
    }
}
