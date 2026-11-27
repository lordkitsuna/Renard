# Test inventory and ignored-test audit (test-audit-1, Nov 2026)

Facts, one per line. Counts are `#[ignore]` attributes across `crates/` (the two
doc-comment mentions of `#[ignore]` in twitch_live_tests.rs / twitch_live_loop.rs
headers are not attributes and are not counted).

## Totals and groups
- Total ignored tests: **384**.
- `#[ignore = "requires test database"]`: **334** (the "db suite").
- Network-reason ignores: **48**, plus 2 formerly reasonless `#[ignore]` with `net_`
  names (fixed in test-audit-1) = **50** tests selected by the `net_` filter.
- Reason breakdown of the 48: 38 "requires network access to YouTube", 1 "live: runs
  the real binary against YouTube" (`net_binary_...`, server/tests/binary_smoke.rs),
  3 relay lookups (1 each SponsorBlock / DeArrow / Return YouTube Dislike,
  relay/tests/live_relay.rs), 2 "requires network access to the relay servers"
  (server/tests/live_relay.rs), 6 Twitch (2 sources/tests/net_twitch.rs,
  2 with per-test GQL reasons, 2 unit tests in sources/src/twitch.rs + twitch/vod.rs).
- Every network test function name starts with `net_`, so `--ignored net_` selects
  exactly the 50 network tests and the db command's `--skip net_` excludes them.
- `net_browser_ui_smoke` is deliberately NOT `#[ignore]`d: it runs in the regular
  suite (docs/DECISIONS.md).
- There are no `known_broken` tests; `--skip known_broken` in the documented commands
  is a harmless no-op.

## Commands per group
- Regular suite: `cargo test -q --workspace -j 8` (includes `net_browser_ui_smoke`
  and `every_ignore_attribute_has_a_reason`).
- db suite: `cargo test -q --workspace --target-dir target/b3 -j 8 --no-fail-fast -- --ignored --skip known_broken --skip net_`
- Network suite: `cargo test -q --workspace --target-dir target/b4 -j 8 --no-fail-fast -- --ignored net_ --skip known_broken`
- The db harness (`crates/db/src/testing.rs`) takes the URL from an env var else the
  gitignored `.agent-db-url` found by walking up; every test asserting DB reachability
  fails at `testing.rs:43` with `PoolTimedOut` while the DB host is down or saturated.

## Guard test
- `crates/server/tests/repo_hygiene.rs::every_ignore_attribute_has_a_reason` fails if
  any non-comment source line contains `#[ignore]` without a reason string; plain std
  file scan of `crates/`, no new dependencies; floor assert catches a broken scan.

## Classification (runs of Nov 26-27, 2026)
- Network suite: 50/50 selected; all pass except one environmental flake below.
- Environmental (upstream, not code): `net_twitch_vod_playback`
  (server/tests/twitch_vod_routes.rs) failed once with `the vod list works:
  Other("service error")` from the public Twitch endpoints; passed on rerun and in
  a full clean run. YouTube "Sign in to confirm you're not a bot" failures: none
  observed in these runs.
- Known flake (AGENTS.md): `net_comment_with_replies_has_replies_page` — passed in all
  runs of this audit.
- db suite, final run Nov 27 (DB host back up): **334 passed / 0 failed** (98 test-binary
  result lines; `--ignored --skip known_broken --skip net_` selects exactly the 334
  db-reason ignores). No failing or flaky db test was found: during the Nov 26-27 outage
  ALL 334 had failed only with `PoolTimedOut` at `testing.rs:43` (reachability check),
  so those failures were environmental, not test logic.
- Regular suite, final run Nov 27: **950 passed / 0 failed / 384 ignored** (98 binaries);
  includes the 9 `twitch_follows` tests (9/9 pass with the DB up) and the guard test.
  First attempt: 949 / 1 — `net_browser_ui_smoke` failed with `FAILED required checks:
  sponsorblock_loaded` (the `/sponsors/...` fetch aborted in-browser); passed on immediate
  rerun (14 s). Classified flaky/environmental, not touched.
- Network suite full run Nov 26: 50 passed / 0 failed (fresh, no flakes that day).
- Builder-report caveat learned this audit: two builder reports disagreed with
  self-verified foreground reruns of the same commands (inflated per-binary sums);
  for this repo compute totals from the `test result:` lines and spot-check by rerunning
  the suite in the foreground.

## Findings (for test-audit-2)
- `crates/server/tests/twitch_follows.rs` (commit 3c3aebf): 9 tests call
  `db::TestDb::new()` but carry NO `#[ignore]`, so they run in the regular suite and
  fail with `PoolTimedOut` whenever the test DB is unreachable. Either they need the
  standard db-reason ignore (audit-2 decision) or a no-DB mode.
- The test DB host was unreachable on the evening of Nov 26 (ConnectionRefused); a
  regular-suite run concurrent with the full db suite also hit `PoolTimedOut` on the
  9 twitch_follows tests — run the db suite and the regular suite sequentially.
- Prompt-era estimate "~45 network" undercounts: actual is 50 selected / 48 reasons.
