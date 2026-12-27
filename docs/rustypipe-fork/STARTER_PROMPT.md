# Starter prompt: Renard's own fork of rustypipe

Paste everything below the line into a new session. The session works in
the **fork's own repository**, not in Renard's. Renard is read for
reference and changes only at the end, in one small step, to depend on
the fork.

---

## Goal

Maintain rustypipe as Renard's own fork, in a separate repository: a
fork of upstream rustypipe (`https://codeberg.org/ThetaDev/rustypipe`,
the `repository` of its 0.11.4 crate).

- **Today:** Renard carries rustypipe 0.11.4 copied into its tree
  (`vendor/rustypipe`) with 23 local patches, wired in with
  `[patch.crates-io]`. Its tests cannot run there.
- **The fork:** gets those patches as commits on top of upstream's
  0.11.4, runs its own tests, and takes the new work. Renard then pulls it
  in as a git dependency.
- **Why (owner, 12-27):** upstream has not released since 0.11.4
  (2025-04-23), and Renard needs requests that look exactly like
  YouTube's own web page. A separate repo also keeps this work from
  conflicting with sessions working in Renard.

The first new feature is gzipped request bodies, as the browser sends
them (see "What we need now").

## Setup (the owner does the first step)

1. The owner creates the fork repository on their GitHub account (for
   example `rustypipe`) and gives the session its SSH URL. Codeberg
   cannot be forked into GitHub with a button: a new repo with upstream's
   history pushed to it is the fork.
2. Clone it into its own folder next to the Renard clone, never inside
   Renard's tree. Add upstream as the remote `upstream`. Check that tag
   `v0.11.4` exists there (it is the base); if it is named differently,
   find the commit that matches the 0.11.4 release and say so.
3. Use the same git identity Renard's commits use (the repo-local one
   in Renard's clone) and the same commit trailers.

## Owner decisions (12-27)

- The fork lives in its own repo. Renard keeps `vendor/rustypipe` until
  the fork is ready. Then one Renard change switches to the fork: a git
  dependency pinned to a tag or commit, `vendor/` removed, `Cargo.lock`
  updated.
- Gzip request bodies are approved (`flate2`; Renard's `Cargo.lock`
  already has it through reqwest's `gzip` feature).
- The fork's existing dev-dependencies (`insta`, `rstest`, `path_macro`,
  `tokio-test`, `tracing-test`) are fine in its own repo. Ask the owner
  before adding any other dependency.
- Keep rustypipe's GPL-3.0 licence and notices. Renard is
  AGPL-3.0-or-later, which may include GPL-3.0 code.

## Read first (in the Renard repo, read only)

1. Renard's `AGENTS.md`: its rules on secrets, tests, notes and commits
   apply to this work too. Also `STYLE.md` for anything new you write.
2. `vendor/rustypipe/PATCHES.md`: every change made so far (patches
   1–23), with the files each touched. This is what the fork must carry.
3. `docs/DECISIONS.md`: "YouTube" and "Signed-in SABR first", including
   "Playback reports", "Fetch like the page" and "Fork rustypipe" (12-27).
4. `docs/inventory/sabr-wire.md`, these sections: "Browser identity
   (sabr-web-6)", "Playback reports (yt-watch-reports)" and "The page's
   own fetch (yt-get-watch)". They hold the captured facts the requests
   must match.
5. `HISTORY.md`: entries `sabr-web-6`, `yt-watch-reports` and
   `yt-get-watch`.
6. The only user of the crate is Renard's `crates/extractor`
   (`rusty_pipe_extractor.rs` and the `convert` and `*_convert` modules),
   plus one live test in `crates/server`. That is the public API the fork
   must keep, or change together with Renard.

## Where things stand (12-27)

- YouTube refuses every signed-in player call from Renard for the
  owner's throwaway account ("Video unavailable"). Real Chrome on the
  same server address, signed in to the same account, plays everything.
  So the account is fine, and Renard's requests are what get refused.
- Two changes went in for that:
  - yt-watch-reports (patch 22): playback reports like the page's.
  - yt-get-watch (patch 23): the signed-in fetch uses the page's
    `get_watch` request instead of `player` + `next`.

  Neither was deployed or checked against YouTube yet when this was
  written; Renard's `git log` and `PLAN.md` say whether they are now.
- **While the fork is in progress, Renard may still change
  `vendor/rustypipe`.** Before the switch, port every patch added after
  23 (check `PATCHES.md` for new numbers).
- Next after the fork, owner-approved: "keeper-fetch". The session
  keeper's real Chromium fetches the signed-in player data for Renard.
  It is not part of this work, but the fork must not make it harder.

## What we need now

1. **Patches as commits.** On a branch from upstream's 0.11.4, apply
   Renard's patches 1–23, one commit each (or a few commits that group
   them, if the history makes that clearer), with the patch's number and
   name in the message.
   - Get each change by diffing Renard's `vendor/rustypipe/src` (and
     `testfiles`) against upstream's 0.11.4.
   - The vendored `Cargo.toml` is the registry's normalized form: port
     its dependency changes into upstream's real `Cargo.toml`, not the
     file.
   - When the branch is done, `src/` must match Renard's vendored copy
     exactly: check it with a diff.
2. **Its tests run.** `cargo test` in the fork passes, or the failures
   are listed with their causes.
   - Upstream's tests that talk to YouTube must be kept apart: ignored or
     behind a feature, never run by default. Renard's network-test rule
     applies (see below).
   - Snapshot tests that the patches changed get their snapshots
     updated, one commit per patch area, with a reason.
   - New fixtures contain no account data: anonymous answers, or
     redacted ones.
3. **Lints.** Patch 5 silences all warnings with `#![allow(warnings)]`.
   In the fork, remove it and fix what appears, or propose a plan to the
   owner if that is large. Don't add new `#[allow]`.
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
     where the watch-next and feed answers carry it per item, and expose
     it so Renard can pass it through from the link the viewer clicked.
   - The page's context extras: `configInfo`, `deviceExperimentId`,
     `rolloutToken`, `clickTracking`, `adSignalsInfo`,
     `request.consistencyTokenJars`. Find out which come from earlier
     answers (`responseContext`) or cookies, and which only the page's
     JS makes. Write down which are reachable. The keeper-fetch step
     covers the rest.

   Each field the fork can source honestly is its own commit, with its
   capture fact and a layout test. Renard's
   `the_get_watch_body_is_laid_out_like_the_browsers`
   (`crates/extractor/src/rusty_pipe_extractor.rs`) shows the form; the
   fork can now hold such tests itself.
6. **The switch (the last step, in Renard).** Once the owner agrees the
   fork is ready, one Renard change, in a Renard session or this one:
   - depend on the fork by git URL, pinned to a tag or commit;
   - drop `[patch.crates-io]`, `exclude = ["vendor"]` and
     `vendor/rustypipe`;
   - move the changelog out of `PATCHES.md`;
   - update AGENTS.md's `vendor/rustypipe/` line, `docs/ARCHITECTURE.md`
     and docs/dev-environment.md;
   - run all of Renard's checks, the network tests included (ask first).

## Rules that matter most here

- **Network tests (owner 12-27):** YouTube-facing tests run once per batch
  of changes before a deploy, never per commit, and at most one rerun.
  Ask the owner before each such run, in the fork too. Default test runs
  make no YouTube traffic. No ad-hoc probes against YouTube (yt-dlp,
  scripts, curl) without asking.
- **Secrets:** captures of the throwaway account live only in Renard's
  `.agent-tmp/re/raw/` and contain live cookies and tokens. Never print
  their values.
  - Read them only through redacting scripts. `.agent-tmp/re/player_cmp.cjs`
    prints header names and body key trees with tokens shown only as
    lengths. `.agent-tmp/har/sanitize_har.py` is the HAR equivalent.
  - Never copy any part of them into the fork.
- **Behaviour must not change by accident:** the ported patches change
  nothing beyond what `PATCHES.md` says. Every new behaviour has its own
  commit and test, and a line in the fork's changelog.
- Working notes go in a gitignored `.agent-tmp/` folder in the fork
  (`TASK.md`, `WORK.md`, `FINDINGS.md`, as Renard's AGENTS.md describes).
  The earlier session's findings are in Renard's local
  `.agent-tmp/FINDINGS.md` (not in its repo): see its 12-27 sections.

## Done means

- The fork's branch carries patches 1–23 (plus any newer ones), its
  tests pass by default without YouTube traffic, and it has no blanket
  `#![allow(warnings)]`.
- Desktop WEB requests send gzipped bodies like the browser's, with a
  test.
- A changelog in the fork lists each Renard change.
- A list for the owner of which page fields (point 5) could be sourced
  and which could not, as input for keeper-fetch.
- The switch (point 6) is either done, with all of Renard's checks
  passing, or written up for a Renard session to do.
