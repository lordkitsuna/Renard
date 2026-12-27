# Starter prompt: Renard's own fork of rustypipe

Paste everything below the line into a new session in the Renard repo.

---

## Goal

Turn `vendor/rustypipe` into Renard's own maintained crate. Today it is
rustypipe 0.11.4 from crates.io with 23 local patches. It sits outside
the workspace, wired in with `[patch.crates-io]`. Its own tests cannot run
here, and it is still built against upstream's layout. The owner decided
(12-27) to fork it fully. Upstream has not released since 0.11.4
(2025-04-23), and Renard now needs requests that look exactly like
YouTube's own web page. A patch file per change no longer fits that.

The first new feature the fork must make possible is gzipped request
bodies, as the browser sends them (see "What we need now").

## Owner decisions that start this work (12-27)

- Fork rustypipe fully into the repo. This request itself is the owner's
  approval to change `Cargo.toml`, `Cargo.lock` and `vendor/`, and to
  move the crate. Say in each commit what moved.
- Gzip request bodies: approved. `flate2` is already in `Cargo.lock`
  (transitively, through reqwest's `gzip` feature). Using it directly
  adds a direct dependency; name it in the commit message.
- **Ask the owner before** adding any other dependency, including the
  fork's own dev-dependencies (`insta`, `rstest`, `path_macro`,
  `tokio-test`, `tracing-test` in `vendor/rustypipe/Cargo.toml`). List
  them with what each test needs, and ask once.
- Keep the GPL-3.0 licence and notices of rustypipe's files: Renard is
  AGPL-3.0-or-later, which may include GPL-3.0 code, but the notices stay.
  Name the origin (rustypipe 0.11.4, its upstream URL in `PATCHES.md`) in
  the crate's README.

## Read first

1. `AGENTS.md` (all rules apply). Then `STYLE.md`, `docs/ARCHITECTURE.md`
   and `PLAN.md`.
2. `vendor/rustypipe/PATCHES.md`: every change made so far (patches
   1–23), with the files each touched. This is the fork's history. Keep
   it as a changelog in the new crate.
3. `docs/DECISIONS.md`: "YouTube" and "Signed-in SABR first", including
   "Playback reports" and "Fetch like the page" (12-27).
4. `docs/inventory/sabr-wire.md`, these sections: "Browser identity
   (sabr-web-6)", "Playback reports (yt-watch-reports)" and "The page's
   own fetch (yt-get-watch)". They hold the captured facts the requests
   must match.
5. `HISTORY.md`: entries `sabr-web-6`, `yt-watch-reports` and
   `yt-get-watch`.
6. The only user of the crate is `crates/extractor`
   (`rusty_pipe_extractor.rs` and the `convert` and `*_convert` modules),
   plus `crates/server` (one live test). Inventory which public API
   Renard actually calls before cutting anything.

## Where things stand (12-27)

- YouTube refuses every signed-in player call from Renard for the
  owner's throwaway account ("Video unavailable"). Real Chrome on the
  same server address, signed in to the same account, plays everything.
  So the account is fine, and Renard's requests are what get refused.
- Two changes went in for that:
  - yt-watch-reports (patch 22): playback reports like the page's.
  - yt-get-watch (patch 23): the signed-in fetch uses the page's
    `get_watch` request instead of `player` + `next`.

  Neither is deployed or checked against YouTube yet at the time of
  writing. Read `git log` and `PLAN.md` to see whether they are now.
- Next after this fork, owner-approved: "keeper-fetch". The session
  keeper's real Chromium fetches the signed-in player data for Renard.
  It is not part of this work, but the fork must not make it harder.

## What we need now

1. **The move.** Make the crate a workspace member, for example
   `crates/rustypipe` (keep the package name `rustypipe` at first, so
   `crates/extractor` does not change). Drop `[patch.crates-io]` and the
   `exclude = ["vendor"]` entry, and point the workspace dependency at the
   path.
   - Restore a normal `Cargo.toml`: the vendored one is the registry's
     normalized form.
   - Do it as a pure move first, in its own commit, with no
     reformatting.
2. **Lints.** The workspace lints and `clippy -D warnings` will not pass
   on 37,000 lines of upstream code. Patch 5 even silences warnings with
   `#![allow(warnings)]`. STYLE.md forbids new `#[allow]`.
   - Propose a plan to the owner before applying one. For example: the
     crate opts out of the workspace lint table at first, with its own
     table, then a cleanup step by step, until it takes the workspace's
     rules.
   - Do not weaken the workspace's own lints.
3. **Its tests run.** Make the fork's unit tests part of
   `cargo test --workspace`, once the owner approves the dev-dependencies.
   - Tests that talk to YouTube must be named `net_*` and ignored like
     Renard's (see "Network tests" below).
   - Fixtures must contain no account data: use anonymous answers only,
     or redact them.
4. **Gzip request bodies.** The browser sends every `/youtubei/v1/*` POST
   with `content-encoding: gzip` and a gzipped JSON body (captures 12-24
   and 12-27). Do the same for the desktop WEB requests
   (`desktop_request_builder` in `src/client/mod.rs`, which builds
   `get_watch`, `next` and the rest), and set the header in the browser's
   position in the header order (sabr-wire.md "Browser identity").
   - A test checks that the body decompresses to the same JSON and that
     the headers are in order.
   - The answer side is unchanged: reqwest already decompresses
     responses.
5. **Page fields we do not send yet.** The `get_watch` body
   (sabr-wire.md "The page's own fetch") lacks:
   - `playerRequest.params`: the clicked link's `playerParams`. Find
     where the watch-next and feed answers carry it per item, and whether
     Renard can pass it through from the link the viewer clicked.
   - The page's context extras: `configInfo`, `deviceExperimentId`,
     `rolloutToken`, `clickTracking`, `adSignalsInfo`,
     `request.consistencyTokenJars`. Find out which come from earlier
     answers (`responseContext`) or cookies, and which only the page's
     JS makes. Write down which are reachable. The keeper-fetch step
     covers the rest.

   Each field the fork can source honestly is a separate small change,
   each with its capture fact and a layout test like
   `the_get_watch_body_is_laid_out_like_the_browsers` in
   `crates/extractor/src/rusty_pipe_extractor.rs`.
6. **Clean-ups for later**, once the above is in: drop unused modules
   (check the inventory from "Read first" point 6; Renard uses music
   search), remove upstream's own report and cache files if Renard
   doesn't use them, and replace patch-style comments with normal docs.

## Rules that matter most here

- **Network tests (owner 12-27):** YouTube-facing tests run once per batch
  of commits before a deploy, never per commit, and at most one rerun.
  Ask the owner before each such run. Regular checks make no YouTube
  traffic: run them with
  `env -u RENARD_BROWSER_RUNNER -u RENARD_REQUIRE_BROWSER` after sourcing
  `.agent-tmp/tools/env.sh`. No ad-hoc probes against YouTube (yt-dlp,
  scripts, curl) without asking.
- **Secrets:** captures of the throwaway account live only in
  `.agent-tmp/re/raw/` and contain live cookies and tokens. Never print
  their values.
  - Read them only through redacting scripts. `.agent-tmp/re/player_cmp.cjs`
    prints header names and body key trees with tokens shown only as
    lengths. `.agent-tmp/har/sanitize_har.py` is the HAR equivalent.
  - Never commit any part of them.
- **Behaviour must not change by accident:** the fork's first commits are
  moves. Every behaviour change has its own commit, test and
  `HISTORY.md` entry.
- Working notes go in `.agent-tmp/` (`TASK.md`, `WORK.md`, `FINDINGS.md`)
  as AGENTS.md says. The earlier session's findings are in
  `.agent-tmp/FINDINGS.md` (local, not in the repo): see its 12-27
  sections.

## Done means

- `vendor/` is gone (or holds nothing of rustypipe), and the crate builds
  as a workspace member.
- All checks pass: fmt, build without warnings, clippy, regular tests and
  database tests, with the crate's own tests included once approved.
- Desktop WEB requests send gzipped bodies like the browser's.
- `PLAN.md`, `HISTORY.md`, `docs/ARCHITECTURE.md` (the crate list) and
  `docs/inventory/tests.md` are updated.
- The changelog (the former `PATCHES.md`) lives in the new crate, and
  AGENTS.md's `vendor/rustypipe/` line points to it.
- A list for the owner of what could not be sourced for the page fields
  (point 5), as input for keeper-fetch.
