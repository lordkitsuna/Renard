# PROGRESS

## State
Main on `main`, up to date through twitch-vod-2: `/ui/tw/v/{id}` VOD page (metadata, proxied
thumb, Shaka with quality selector, ±5 s keys, resume), "Past broadcasts" on `/ui/tw/{login}`
with `?cursor=`, friendly 404/503 pages; VOD data stays out of the Piped routes. The twitch.js
island carries `data-twitch-login` / `data-twitch-vod`. Gotchas and rules moved out of this
file into `docs/DECISIONS.md` and `docs/inventory/*.md`.

## Next
1. **Test audit**: inventory and revive the 384 `#[ignore]`d tests (test names vs actual
   checks; the suite is growing per AGENTS).
2. **Twitch chat on the VOD/live pages**: chat box attached to the `twitch.js` island (chat is
   live-only; pages already carry `data-twitch-login`). Note: no chat-relay code found in the
   tree — see the HISTORY.md caveat about the "twitch-live-4" Done line.
3. Cleanup part 3: the `subscriptions.rs` split.
