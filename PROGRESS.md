# PROGRESS

## State
readiness-2 is done (first-deploy fixes, logging, CLI, filter/tab acceptance — see
docs/READINESS.md marks). yt-research-1 is done: per-user YouTube sign-in + SABR research,
no product code — findings and the full sub-step plan live in `docs/research/yt-auth-sabr.md`.
Headline (2026-11-30 anonymous probes): plain adaptive URLs still work on our IOS client
(canary far from firing), TVHTML5 is already bot-checked, and YouTube already ships
`serverAbrStreamingUrl` in the IOS response. OAuth device-code login is dead (yt-dlp wiki);
cookies are the only per-user path. SABR is implementable with no new dependency.

## Next
Owner picks the first sub-step from `docs/research/yt-auth-sabr.md` §4 (recommended order:
yt-auth-1 credential plumbing → yt-auth-2 cookie storage (needs schema approval) →
yt-auth-3 settings UI + "Test my cookies" → yt-auth-4 fallback + cache isolation →
yt-sabr-1/2/3 SABR codec, session, serving; yt-patch-1/2 vendor patches as noted).
Open owner decisions are listed at the top of that doc (schema, codec choice, test-request
policy, PO-tokens-out confirmation, UI risk copy). Twitch chat send UI (twitch-send-2) and
the readiness-3 web UI gaps remain queued.
