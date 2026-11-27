# PROGRESS

## State
Main on `main`, up to date through test-audit-2: the 9 `twitch_follows` tests now carry
the standard db-reason ignore, so the ignored-test totals are 393 = 343 "requires test
database" (the db suite) + 50 `net_` network tests, and the regular suite no longer fails
when the test DB is down. The no-op `--skip known_broken` was dropped from the documented
suite commands. Final validation Nov 27: db 343/343, network 50/50, regular
941 passed / 0 failed / 393 ignored; `net_browser_ui_smoke` passed 4 runs in a row (its
sponsorblock_loaded flake did not recur and was left as-is — cause not found). Gotchas and
rules live in `docs/DECISIONS.md` and `docs/inventory/*.md`.

## Next
1. **Twitch chat on the VOD/live pages**: chat box attached to the `twitch.js` island
   (chat is live-only; pages already carry `data-twitch-login`). Note: no chat-relay code
   found in the tree — see the HISTORY.md caveat about the "twitch-live-4" Done line.
2. Cleanup part 3: the `subscriptions.rs` split.
