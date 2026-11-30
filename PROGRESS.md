# PROGRESS

## State
readiness-2 is done: first-deploy fixes from `docs/READINESS.md` — INSTALL.md
first user (`--admin`) + unix-socket listen mode unified with the example
config + Backups/Upgrade sections; access/request logging with `log_level` +
RUST_LOG (tiny stderr logger, no new deps); `--version` and `check-config`
CLI commands; `/search` accepts all Piped filter names (unknown degrades to
`all`); `/channels/tabs` accepts our JSON and upstream's base64 data forms.
Fixed audit items are marked in `docs/READINESS.md` ("fixed in readiness-2").
Remaining audit items not in this step: `/clips`, error-body shape,
500-vs-404, `/ui/watch` autoplay AbortError, and the web UI gaps.

## Next
Owner decides on readiness-3 = web UI gaps (from the readiness audit table B):
history page UI, user-playlist management page (create/rename/delete/add, API
already exists), and a subscriptions import page (Piped/OPML/Takeout, API-only
today: `POST /x/import/subscriptions`). After that: YouTube-auth/SABR research
for the player. Twitch chat send UI (twitch-send-2) is also queued.
