use regex::Regex;
use reqwest::Client;
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};

use crate::{
    error::{internal::DeobfError, Error},
    report::{Level, Report, Reporter, RustyPipeInfo},
    util,
};

pub struct Deobfuscator {
    ctx: Context,
}

/// rustpiped patch 12: the evaluated solver of the current player,
/// shared by every player request. Evaluating the 4+ MB preprocessed
/// player costs 0.3-0.8 s of CPU on the calling (async) thread, so it is
/// done once per player version instead of once per request.
static SHARED: std::sync::Mutex<Option<(DeobfKey, std::sync::Arc<Deobfuscator>)>> =
    std::sync::Mutex::new(None);

/// What identifies the solver code of one [`DeobfData`].
#[derive(PartialEq, Eq)]
struct DeobfKey {
    js_url: String,
    sts: String,
    sig_len: usize,
    nsig_len: usize,
    code_hash: u64,
}

impl DeobfKey {
    fn of(data: &DeobfData) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        data.sig_fn.hash(&mut hasher);
        data.nsig_fn.hash(&mut hasher);
        Self {
            js_url: data.js_url.clone(),
            sts: data.sts.clone(),
            sig_len: data.sig_fn.len(),
            nsig_len: data.nsig_fn.len(),
            code_hash: hasher.finish(),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeobfData {
    pub js_url: String,
    pub sig_fn: String,
    pub nsig_fn: String,
    pub sts: String,
}

impl DeobfData {
    /// Download and extract the latest deobfuscation data from YouTube
    ///
    /// Creates a report if the data could not be extracted
    pub async fn extract(http: &Client, reporter: Option<&dyn Reporter>) -> Result<Self, Error> {
        let js_url = get_player_js_url(http).await?;
        let player_js = get_response(http, &js_url).await?;
        tracing::debug!("downloaded player.js from {}", js_url);

        // The solver needs a few CPU seconds per player version (rquickjs 0.15):
        // keep it off the async worker threads (rustpiped patch 10).
        let (res, player_js) = {
            let js_url = js_url.clone();
            tokio::task::spawn_blocking(move || {
                let res = Self::extract_fns(&js_url, &player_js);
                (res, player_js)
            })
            .await
            .map_err(|e| DeobfError::Other(format!("deobfuscation task failed: {e}").into()))?
        };

        if let Err(e) = &res {
            if let Some(reporter) = reporter {
                let report = Report {
                    info: RustyPipeInfo::new(None, None),
                    level: Level::ERR,
                    operation: "extract_deobf",
                    error: Some(e.to_string()),
                    msgs: vec![],
                    deobf_data: None,
                    http_request: crate::report::HTTPRequest {
                        url: &js_url,
                        method: "GET",
                        req_header: None,
                        req_body: None,
                        status: 200,
                        resp_body: player_js,
                    },
                };
                reporter.report(&report);
            }
        }
        res
    }

    /// Extract the deobfuscation code from the player JS with the vendored
    /// yt-dlp-ejs solver (rustpiped patch 10; the old regex extraction no
    /// longer matched YouTube's player). `sig_fn` holds the solver's
    /// preprocessed player, which defines both `deobf_sig` and `deobf_nsig`;
    /// `nsig_fn` stays empty. The result is checked once before it is cached.
    pub fn extract_fns(js_url: &str, player_js: &str) -> Result<Self, Error> {
        let sts = get_sts(player_js)?;
        let preprocessed = ejs_preprocess(player_js)?;
        let data = Self {
            js_url: js_url.to_owned(),
            sig_fn: ejs_wrapper(&preprocessed),
            nsig_fn: String::new(),
            sts,
        };
        verify(&data)?;
        Ok(data)
    }
}

impl Deobfuscator {
    /// The shared solver for `data`: reused while the player is the same,
    /// rebuilt (and the old one dropped) when it changes (patch 12).
    pub fn shared(data: &DeobfData) -> Result<std::sync::Arc<Self>, DeobfError> {
        let key = DeobfKey::of(data);
        if let Ok(slot) = SHARED.lock() {
            if let Some((cached, deobf)) = slot.as_ref() {
                if *cached == key {
                    return Ok(std::sync::Arc::clone(deobf));
                }
            }
        }
        // Built outside the lock: concurrent first requests may each build
        // one; the last stored wins, and all of them work.
        let deobf = std::sync::Arc::new(Self::new(data)?);
        if let Ok(mut slot) = SHARED.lock() {
            *slot = Some((key, std::sync::Arc::clone(&deobf)));
        }
        Ok(deobf)
    }

    /// Instantiate a new deobfuscator with the given data
    pub fn new(data: &DeobfData) -> Result<Self, DeobfError> {
        let rt = Runtime::new()?;
        let ctx = Context::full(&rt)?;
        ctx.with(|ctx| {
            let mut opts = rquickjs::context::EvalOptions::default();
            opts.strict = false;
            ctx.eval_with_options::<(), _>(data.sig_fn.as_bytes(), opts)?;
            let mut opts = rquickjs::context::EvalOptions::default();
            opts.strict = false;
            ctx.eval_with_options::<(), _>(data.nsig_fn.as_bytes(), opts)
        })?;
        Ok(Self { ctx })
    }

    /// Deobfuscate the `s` parameter from the `signature_cipher` field
    pub fn deobfuscate_sig(&self, sig: &str) -> Result<String, DeobfError> {
        let res = self
            .ctx
            .with(|ctx| call_fn(&ctx, DEOBF_SIG_FUNC_NAME, sig))?;
        tracing::trace!("deobf sig: {sig} -> {res}");
        Ok(res)
    }

    /// Deobfuscate the `n` stream URL parameter to circumvent throttling
    pub fn deobfuscate_nsig(&self, nsig: &str) -> Result<String, DeobfError> {
        let res = self
            .ctx
            .with(|ctx| call_fn(&ctx, DEOBF_NSIG_FUNC_NAME, nsig))?;
        tracing::trace!("deobf nsig: {nsig} -> {res}");
        if res.starts_with("enhanced_except_") || res.ends_with(nsig) {
            return Err(DeobfError::Other("nsig fn returned an exception".into()));
        }
        Ok(res)
    }
}

const DEOBF_SIG_FUNC_NAME: &str = "deobf_sig";
const DEOBF_NSIG_FUNC_NAME: &str = "deobf_nsig";


/// yt-dlp-ejs solver bundles (vendor/yt-dlp-ejs, see its README).
const EJS_LIB: &str = include_str!("../../yt-dlp-ejs/lib.min.js");
const EJS_CORE: &str = include_str!("../../yt-dlp-ejs/core.min.js");
/// QuickJS stack budget for the solver (meriyah recurses deeply over the
/// player AST; 1 MiB overflowed on aarch64, 2026-12-06).
const EJS_MAX_STACK_BYTES: usize = 16 * 1024 * 1024;
/// Native stack of the thread that runs the solver (must exceed the
/// QuickJS budget above).
const EJS_THREAD_STACK_BYTES: usize = 32 * 1024 * 1024;
/// QuickJS lacks `structuredClone`, which the solver uses on its own AST
/// templates (plain objects, arrays, primitives, regexes).
const EJS_PRELUDE: &str = r#"
if (typeof globalThis.structuredClone !== "function") {
  globalThis.structuredClone = function clone(v) {
    if (v === null || typeof v !== "object") return v;
    if (v instanceof RegExp) return new RegExp(v.source, v.flags);
    if (Array.isArray(v)) return v.map(clone);
    const out = {};
    for (const k of Object.keys(v)) out[k] = clone(v[k]);
    return out;
  };
}
globalThis.require = (name) => lib.lib[name];
"#;

/// Run the solver over the player and return its preprocessed player code (a
/// function body taking `_result` and setting `_result.n` / `_result.sig`).
fn ejs_preprocess(player_js: &str) -> Result<String, DeobfError> {
    let player_js = player_js.to_owned();
    std::thread::Builder::new()
        .name("ejs-solver".into())
        .stack_size(EJS_THREAD_STACK_BYTES)
        .spawn(move || ejs_preprocess_on_this_thread(&player_js))
        .map_err(|e| DeobfError::Other(format!("ejs solver thread: {e}").into()))?
        .join()
        .map_err(|_| DeobfError::Other("ejs solver thread panicked".into()))?
}

fn ejs_preprocess_on_this_thread(player_js: &str) -> Result<String, DeobfError> {
    let rt = Runtime::new()?;
    rt.set_max_stack_size(EJS_MAX_STACK_BYTES);
    let ctx = Context::full(&rt)?;
    ctx.with(|ctx| {
        let run = || -> rquickjs::Result<rquickjs::Object> {
            ctx.eval::<(), _>(EJS_LIB)?;
            ctx.eval::<(), _>(EJS_PRELUDE)?;
            ctx.eval::<(), _>(EJS_CORE)?;
            ctx.globals().set("__ejs_player", player_js)?;
            ctx.eval(
                r#"(jsc.default || jsc)({type: "player", player: __ejs_player, output_preprocessed: true, requests: []})"#,
            )
        };
        let out = match run() {
            Ok(out) => out,
            Err(rquickjs::Error::Exception) => {
                // Name the JavaScript exception instead of QuickJS's generic
                // "Exception generated by QuickJS".
                let thrown = ctx.catch();
                let message = thrown
                    .as_exception()
                    .and_then(|e| e.message())
                    .or_else(|| thrown.as_string().and_then(|s| s.to_string().ok()))
                    .unwrap_or_else(|| "unknown exception".to_owned());
                return Err(DeobfError::Other(format!("ejs solver: {message}").into()));
            }
            Err(e) => return Err(e.into()),
        };
        let kind: String = out.get("type")?;
        if kind != "result" {
            let error: Option<String> = out.get("error")?;
            return Err(DeobfError::Other(
                format!("ejs solver: {}", error.unwrap_or_default()).into(),
            ));
        }
        let pre: Option<String> = out.get("preprocessed_player")?;
        pre.filter(|p| !p.is_empty())
            .ok_or(DeobfError::Extraction("ejs preprocessed player"))
    })
}

/// Script that runs the preprocessed player and exposes the two functions
/// under the names [`Deobfuscator`] calls.
fn ejs_wrapper(preprocessed: &str) -> String {
    format!(
        "var __ejs_result={{n:null,sig:null}};(function(_result){{\n{preprocessed}\n}})(__ejs_result);\
         var {DEOBF_SIG_FUNC_NAME}=__ejs_result.sig;var {DEOBF_NSIG_FUNC_NAME}=__ejs_result.n;"
    )
}

/// Check both functions exist and transform a random input.
fn verify(data: &DeobfData) -> Result<(), DeobfError> {
    let deobf = Deobfuscator::new(data)?;
    let input = util::generate_content_playback_nonce();
    let sig = deobf.deobfuscate_sig(&input)?;
    if sig.is_empty() {
        return Err(DeobfError::Other("sig fn returned an empty string".into()));
    }
    deobf.deobfuscate_nsig(&input)?;
    Ok(())
}

fn call_fn(ctx: &rquickjs::Ctx, fn_name: &str, arg: &str) -> Result<String, rquickjs::Error> {
    let f: rquickjs::Function = ctx.globals().get(fn_name)?;
    f.call((arg,))
}

async fn get_player_js_url(http: &Client) -> Result<String, Error> {
    let resp = http
        .get("https://www.youtube.com/iframe_api")
        .send()
        .await?
        .error_for_status()?;
    let text = resp.text().await?;

    let player_hash_pattern =
        Regex::new(r"https:\\/\\/www\.youtube\.com\\/s\\/player\\/([a-z0-9]{8})\\/").unwrap();
    let player_hash = &player_hash_pattern
        .captures(&text)
        .ok_or(DeobfError::Extraction("player hash"))?[1];

    Ok(format!(
        "https://www.youtube.com/s/player/{player_hash}/player_ias.vflset/en_US/base.js"
    ))
}

async fn get_response(http: &Client, url: &str) -> Result<String, Error> {
    let resp = http.get(url).send().await?.error_for_status()?;
    Ok(resp.text().await?)
}

fn get_sts(player_js: &str) -> Result<String, DeobfError> {
    let sts_pattern = Regex::new("signatureTimestamp[=:](\\d+)").unwrap();

    Ok(sts_pattern
        .captures(player_js)
        .ok_or(DeobfError::Extraction("sts"))?[1]
        .to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIG_DEOBF_FUNC: &str = r#"var qB={w8:function(a){a.reverse()}}; var Rva=function(a){a=a.split("");qB.w8(a);return a.join("")};var deobf_sig=Rva;"#;

    #[test]
    fn t_get_sts() {
        assert_eq!(get_sts("x,signatureTimestamp:20393,y").unwrap(), "20393");
    }

    #[test]
    fn t_deobfuscator_runs_wrapped_code() {
        let data = DeobfData {
            js_url: String::new(),
            sig_fn: ejs_wrapper("_result.sig=(a)=>a.split('').reverse().join('');_result.n=(a)=>'x'+a.slice(1);"),
            nsig_fn: String::new(),
            sts: String::new(),
        };
        let deobf = Deobfuscator::new(&data).unwrap();
        assert_eq!(deobf.deobfuscate_sig("abc").unwrap(), "cba");
        assert_eq!(deobf.deobfuscate_nsig("abc").unwrap(), "xbc");
        let plain = DeobfData {
            sig_fn: SIG_DEOBF_FUNC.to_owned(),
            ..data
        };
        assert!(Deobfuscator::new(&plain).is_ok());
    }

    /// Patch 12: one evaluated solver per player, shared across threads.
    #[test]
    fn t_shared_deobfuscator_is_reused_per_player() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Deobfuscator>();
        let first = DeobfData {
            js_url: "https://www.youtube.com/s/player/aaaa/base.js".to_owned(),
            sig_fn: ejs_wrapper("_result.sig=(a)=>a+'1';_result.n=(a)=>'1'+a;"),
            nsig_fn: String::new(),
            sts: "1".to_owned(),
        };
        let a = Deobfuscator::shared(&first).unwrap();
        let b = Deobfuscator::shared(&first).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &b), "the same player reuses one solver");
        let second = DeobfData {
            js_url: "https://www.youtube.com/s/player/bbbb/base.js".to_owned(),
            sig_fn: ejs_wrapper("_result.sig=(a)=>a+'2';_result.n=(a)=>'2'+a;"),
            ..first.clone()
        };
        let c = Deobfuscator::shared(&second).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&a, &c), "a new player gets a new solver");
        assert_eq!(c.deobfuscate_sig("x").unwrap(), "x2");
        let used_elsewhere = std::thread::spawn(move || a.deobfuscate_sig("x").unwrap())
            .join()
            .unwrap();
        assert_eq!(used_elsewhere, "x1", "an older solver keeps working on another thread");
    }
}
