# PROGRESS

## Goal
Self-hosted media server (Piped-compatible API + web UI) for YouTube and Twitch. nginx + PostgreSQL.

## State
Main on `main`. twitch-vod-2 done: `/ui/tw/v/{id}` (title, creator, date, length, views, expiry, proxied
thumb, Shaka player: quality selector from manifest tracks, ±5s keys, resume position); Past broadcasts on
`/ui/tw/{login}` with `?cursor=`, graceful on list failure; friendly 404/503 pages; VOD data stays out of
Piped routes. twitch.js island: `data-twitch-login` / `data-twitch-vod`. `api::proxy_images` now pub for web.

## Plan
See PLAN.md.

## Done (recent)
- twitch-vod-2: VOD page + Past broadcasts (this commit)
- twitch-vod-1a/1b: `/x/streams/twitch/vod/{id}`, `/x/twitch/{login}/videos`
- twitch-live-6: live pages + player; twitch-live-4: chat relay; twitch-live-5: follow UI; twitch-cron-1: VOD scan
Earlier: see HISTORY.md.

## Next
1. **Twitch chat on the VOD/live pages** (chat box attach to `twitch.js` island — chat is live-only,
   page already has `data-twitch-login`; relay exists from twitch-live-4).
2. Cleanup part 3; test audit (test names vs actual checks; per AGENTS the suite is growing).

## Gotchas / rules
- Builders: `builder1` fmt+build+clippy (`target/`), `builder2` regular tests (`target/b2`), `builder3` db
  (`target/b3`), `builder4` network (`target/b4`); own folder each.
- `git pull`/`push` over `https://github.com/lordkitsuna/rustpiped.git` (origin remote won't resolve).
- Builder reports truncated: only a per-binary `test result:` line counts.
- Tests: regular `cargo test -q --workspace --target-dir <dir> -j 8`; db adds `-- --ignored --skip known_broken --skip net_`;
  network adds `-- --ignored net_ --skip known_broken`.
- Network flakes: YouTube "not a bot" confirmations fail sometimes — list, don't touch.
- Browser smoke: `net_browser_ui_smoke` in server/tests/browser_smoke.rs is NOT `#[ignore]`d: run it
  without `--ignored` (it also runs in the regular suite).
- Web tests: unit ones `use crate::testutil::*`; router tests in `crates/server/tests/` via `server::web::router(...)`.
- `web::pages` pub(crate); `web::router` pub.
- Never touch untracked `data/`; scratch only `.agent-tmp/`; no secrets; never psql.
- maud `let` is a pattern; axum 0.8 route overlap `{a}` + literal is fine (matchit 0.8);
  `ProxyImage` Display = `{base}/x/img/{path}?host={h}` — proxy assertions must check the `src=` prefix.
