# PROGRESS

## State
Main on `main`, up to date through test-audit-1: all 384 `#[ignore]` tests inventoried and
classified (334 test-database, 50 network by `net_` name; docs/inventory/tests.md has the
groups, commands and the failing/flaky/environmental list), the 2 reasonless ignores got
reasons, and `crates/server/tests/repo_hygiene.rs` now fails the regular suite if any
`#[ignore]` ever loses its reason. Final validation Nov 27: db 334/334, network 50/50,
regular 950/950 (`net_browser_ui_smoke` flaked once on sponsorblock_loaded, passed on
rerun). Gotchas and rules live in `docs/DECISIONS.md` and
`docs/inventory/*.md`.

## Next
1. **test-audit-2**: revive/fix the failing tests listed in `docs/inventory/tests.md`
   (`net_browser_ui_smoke` sponsorblock_loaded flake, `net_twitch_vod_playback` Twitch
   upstream). First: `crates/server/tests/twitch_follows.rs` — 9 `db::TestDb` tests with NO
   `#[ignore]`, so they run in the regular suite and fail there whenever the test DB is
   unreachable; either give them the standard db-reason ignore or a no-DB mode (owner
   decision; do not weaken tests). Then drop the no-op `--skip known_broken` from the
   documented suite commands (AGENTS.md + docs/inventory/tests.md; no `known_broken` test
   exists).
2. **Twitch chat on the VOD/live pages**: chat box attached to the `twitch.js` island
   (chat is live-only; pages already carry `data-twitch-login`). Note: no chat-relay code
   found in the tree — see the HISTORY.md caveat about the "twitch-live-4" Done line.
3. Cleanup part 3: the `subscriptions.rs` split.
