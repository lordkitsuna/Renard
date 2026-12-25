# PROGRESS

## State
fix-kept-web (12-25): the session cookie is `Path=/`, so the web
player's `/streams`, `/x/dash` and `/proxy/sabr` requests carry the
viewer and kept sessions play signed in (before: every web viewer played
as a guest). Login/logout expire the old `/ui` cookie; existing sessions
need one sign-in again. The keeper logs takeovers and cookie write-backs.
android-0 (12-25): documents only. The owner decided on a first-party
Android app (docs/DECISIONS.md); web features against the API:
docs/android/API_GAPS.md; tools: docs/android/TOOLING.md; order: PLAN.md
"Android app". The workspace builds and passes its tests without `android/`.
sabr-web-6 (12-25): every desktop WEB request (player, other Innertube
calls, SABR) presents one browser: the keeper's Chromium as its held
youtube.com page states it (`extractor::keeper_profile`), else Chrome 159
on Linux. Player requests carry the browser's headers, its three-hash
`Authorization` (logged_in = 1, live) and its context; SABR requests its
fetch headers. Not matched: TLS/HTTP2 (owner: later), the gzipped body.
sabr-web-5 (12-24): WEB sessions never send the media start time (seek by
player time), report the player's format choice as a manual quality
pick and the last request's latency, and follow redirects to the target
URL with its own query. Redirect handling for IOS/MWEB still drops the
target's query (see sabr-wire.md; one live redirect lost its session).
sabr-web-3 (12-24): WEB-client SABR sessions (signed-in, or guests with
`player_client = "desktop"`) send the browser's request layout: the live
client version, `en_US`/`X11`, the full player state with the video's
capability block, the browser's padded length prefixes, `cver` and `rn`
from 1. IOS/MWEB sessions are unchanged.
sabr-web-4 (12-24): a viewer whose session the keeper holds gets every
video's /x/dash over SABR as themselves (cookie read live from the
keeper), without `prefer_sabr` or the attestor; a refused session falls
back to the guest path (plain links at once when the attestor is untrusted).
sabr-web-1 (12-24): `[youtube.keeper]` runs one Chromium that holds every
saved YouTube session (a context each, seeded from the stored cookie, one
YouTube page open) and writes the renewed cookies back every 3 minutes;
a signed-out session is marked expired. The install agent must enable it
(INSTALL.md "session keeper") and users re-paste cookies from a private
window that they then close.
sabr-web-2 (12-24): SABR waits out YouTube's wait ticket (a 4–24 s
backoff before the first media) in the stream and the manifest, and the
web player's manifest request allows 45 s; before, the 8 s manifest budget
dropped such sessions to plain links. From a real-browser study on the
owner's desktop (same VPS address): a signed-in WEB session is trusted
there, and a pasted cookie dies within ~15 minutes because the browser
renews __Secure-*PSIDTS every 10 minutes. Plan: PLAN.md "Now".
ops-1 (12-23): fallback/bot-check logging, attestor backoff and pause,
bot check = 503 bot_check. Open: why VISIONOS fails on the owner's VPS
(read the new "the VISIONOS client failed" WARN), and cached VISIONOS
links that 403 after first use there (not reproduced on the dev box).
audit-1 (12-22): fixes for the audit's confirmed bugs and holes (see
HISTORY). Open from the audit: login limiter race and name lock-out, IPv6
/64 buckets, no password change, login_required + registration allowed,
feed cost at large subscription counts, /subscriptions name resolution,
playlist add races, mini-player Expand restart, keyboard shortcuts on
buttons, Retry-After in ms, nginx example (gzip, ssl_protocols).
audio-1 (12-22): SABR asks for the original audio track by id; a dubbed
SABR session falls back; the player has an audio-language picker.
access-1 (12-22): `[accounts] login_required` makes the instance private
(web UI, API, all but signed proxy URLs need a Renard login).
web-4 (12-22): no SABR without a fresh attested visitor; the player
recovers a dead SABR stream from plain links at the same position; ended
sessions are replaced; attest video Big Buck Bunny again (90 s runs).
web-3 (12-22): SABR manifests worse than the plain links fall back to
them; attestor on "Me at the zoo"; systemd drop-in deploy/renard-attestor.conf.
web-1/web-2 (12-22): opt-in visitor attestor (`[youtube.attestor]
chromium`, `xvfb`) makes web-client SABR trusted (owner's server: Rick
Astley at 1440p with audio, seeks fine); SABR re-mints PO tokens on 2/3.
fix-2 (12-21): seeking and long playback work again (VISIONOS client for
plain stream URLs, vendor patch 19); HLS-only videos play (manifest proxy
URLs signed and under /proxy); SABR tokens sent as decoded bytes.
fix-1 (12-21): original audio instead of a dub; botguard test token at
startup/check-config; SABR fallback logged. Open: web-client SABR with
botguard still refused for some videos (status 2/3); googlevideo re-mints
and continues, see HISTORY fix-2. install-1/2 (12-20, 12-21): docs/INSTALL.md rewritten as a step-by-step
Debian/Ubuntu and Arch guide with a "Try it out" walk; README.md; deploy/Containerfile,
deploy/compose.yaml, deploy/config.container.toml, .dockerignore; the unit
now creates /run/renard. Not run on a real machine yet: the owner installs
it on another machine and reports back. ux-6 (12-20): SponsorBlock settings and toasts use readable names with a
short note and colour swatch; a legend under the player names what the bar
shows; "Wide player" (remembered) gives the player the page width. ux-5 (12-20): quiet "Show replies", mobile header (search on its own row)
and watch order (queue and Up next before comments), tap targets, settings
with preferences first and a subtitle picker, Twitch import wording. ux-4 (12-20): channel page sections (pills, `?tab=`), views and dates on
channel uploads and a working Shorts tab (vendor patches 17, 18). ux-3 (12-20): search result-type pills; "Play all" on YouTube and local
playlists; the watch page shows the playlist queue (name, position, entries,
current one marked and scrolled to) and autoplay reuses it. ux-2 (12-20): any live Twitch channel plays (asked from Twitch when not
followed); live playback fixed (Twitch's new token `params`); past broadcasts
as cards. ux-1 (12-20): history page, subscriber counts, collaboration videos,
error and no-accounts pages, text fixes. The rest of the review list: Next.

rebrand-1 (12-19): the project is now Renard (binary `renard`, `deploy/renard.service`,
`RENARD_*` test variables; the key-derivation and CSRF labels keep the old name on
purpose). The web UI uses the Foxden family's Ember theme with a warm light
variant and the new mark. The owner renames the GitHub repository next; the
pull/push URLs in AGENTS.md already name `renard.git`.

sabr-ladder-1 (12-19): SABR plays the full ladder (144p–2160p, AV1/VP9/AVC)
from the start, switches quality up and down and seeks, on mweb + desktop
(botguard) and IOS (botguard off); checked live on this desktop with
`tests/browser/sabr_quality.cjs` (new net test `net_sabr_browser_ladder`).
Fixed on the way: a seek was re-applied on every later request (ping-pong);
drives re-posted from the session frontier (a switched-to format hung);
a request YouTube held without headers blocked every seek; the SABR
identity named mweb while the IOS answer fed it (botguard off); refused
streams (Big Buck Bunny "protected") now get the plain manifest in ~2.5 s;
a fresh install's first SABR video never played (first open ~15 s, the
player cancels the manifest after 10 s; pre-existing): the open now runs
detached; network errors re-post instead of ending the session.
YouTube bot-walls this address for most videos after heavy testing
("Sign in to confirm you're not a bot"); dQw4w9WgXcQ still loads.
secret-required-1 (12-19): `[proxy] hash_secret` is required; the server
(and every CLI subcommand, `check-config`) refuses to start without a
non-blank value. Both example configs set a placeholder to replace.
INSTALL.md documents the secret and a query-free nginx log format for
`authToken`. AGENTS.md smoke command fixed (no `--ignored`, `--nocapture`).
Twitch native chat emotes keep loading: the proxy serves exactly the
emote image URL shape unsigned, and the page always emits the proxy base.
Owner 12-19: LibreTube fork work and translated subtitles parked; SABR is
the priority (fully functional, on this desktop with botguard).
clippy-1100 (12-19): new desktop environment (rustc/clippy 1.100.1, no
pinned toolchain). Newer clippy flagged `result_large_err` twice: `api`
`x_youtube_cookies::caller` now returns `ApiError` (the callers convert
it), `web` `sub_groups::page_user` returns `Box<Response>` like the other
helpers in that file. Baseline here: all suites, the `net_*` tests
(botguard v0.1.2 set) and the browser smoke (16/16) pass. Note:
`net_browser_ui_smoke` has no `#[ignore]`, so it runs in the regular suite
(AGENTS.md now has the right command).
audit-1 (12-14): security audit of routes, tokens, CSRF, proxies, storage;
no access-control hole found. Fixed: `qhash` compared in constant time
(`proxy::qhash_matches`). New guard: `server/tests/auth_sweep_routes.rs`
(70 account routes refuse anonymous, bogus-token, bogus-key and other-user
callers). Open for the owner (PLAN.md Known gaps): nginx logs `authToken`
query strings; the proxy is open without `hash_secret`; `/x/*` read routes
accept a full session token in `?authToken=`.
web-images-1 (12-14): the web UI loads all images through the image proxy
(CSP `img-src 'self' data:`), and the proxy caches popular images in memory
(`[proxy] image_cache_mb`, default 64). docs/DECISIONS.md has the rules.
subs-avatars (12-14): the web subscriptions page fills missing avatars
(every Twitch row, unresolved YouTube rows) from `channel_meta`.
history-ids (12-12): `/x/history` items also carry `service` ("youtube")
and `id` (the video id), named like the media-server feed items.
smoke 12-11 (helper, e9954b9 debug build): 16/16 checks pass in 2 of 3
runs; `autoplay_next` failed once (detail not captured; it follows the
related video YouTube suggests). The cloud run fails every YouTube check
(403 on search). On the helper, every process ends with its `device_bash`
call (nohup, setsid, tmux all killed): run `~/live/smoke-all.sh` in the
foreground; the full run fits in one 180 s call.
live-poll-1 (12-11): `GET /x/live?since=<version>&wait=<s>` is a long-poll
(at most 50 s): answers carry a `version` (which broadcasts are live, not
viewer counts); both live checks call `api::notify_live_changed()` after
writing. `/config` lists `liveLongPoll`; OpenAPI updated.
web-live-1 (12-11): the web feed shows LIVE on YouTube streams that are
live now and lists them in the "Live now" strip (`youtube_live`). PLAN.md:
the media-server section collapsed into Done.
lib-answers (12-11): after the media server's answers (docs/DECISIONS.md):
`GET /x/history/{videoId}`; the Twitch VOD list carries proxied
`thumbnails` and `expiresAt`; `docs/openapi.json` served at
`GET /x/openapi.json` (a test checks every documented path is routed).
Fixed: VOD thumbnails on the web UI's Twitch channel pages never loaded
(template `{width}x{height}` not filled; image route refuses Twitch's CDN).
lib-6 (12-11): YouTube streams that are live now are `kind: "live"` in
`/x/feed` (viewers, first-seen `startedMs`) and listed in `/x/live` next to
Twitch, busiest first. Discovery: an RSS id the Videos tab lacks makes the
refresh read the Live tab; every 3 minutes channels with a live stream or
one scheduled from 30 min ago to 10 min ahead are read again, uncached
(`Extractor::channel_tab_fresh`). Fixed a lost vendor patch: lockup items
(channel tabs) never carried `is_live` / `is_upcoming`. `/config` lists
`youtubeLive`. All four library extensions (lib-1..6) are done.
lib-5 (12-11): a finished Twitch broadcast in `/x/feed` is `vod` (with
`vodId`, `duration`, `expiresAt`, VOD thumbnails at three sizes, playable
at `/x/hls/twitch/vod/{vodId}.m3u8`) or `ended` (no VOD, gone or expired).
The live poll records `stream.archiveVideo.id`; after each round up to 20
finished broadcasts get their VOD looked up (retried while Twitch is still
processing, about an hour). `GET /x/feed/items?ids=service:channelId:id`
(at most 100) returns stored items in feed form plus `missing`. `/config`
lists `twitchArtwork`.
lib-4 (12-11): Twitch items in `/x/feed` carry `login`, `game`, uploader
name/avatar/link and, while live, the live preview as `thumbnail` plus
`thumbnails` (320x180, 640x360, 1280x720, signed, 5-minute cache bucket);
a finished broadcast shows the channel avatar until lib-5. `/x/live` adds
`thumbnail(s)`, `avatar`, `game`, `itemId`. The live poll query gained
`game { displayName }` (checked live); `twitch_live` stores name, avatar
and game.
lib-3 (12-11): `/x/subscriptions` carries each channel's `banner` and
`description` and fresher `name`/`avatar` from a shared `channel_meta`
table: YouTube is stored on every channel fetch plus 10 stale (> 7 days)
channels per 10-minute maintenance round; Twitch hourly in the live loop
(separate `UsersMeta` GQL query, data older than 24 h; field names checked
live). Twitch images in `/x/subscriptions` now go through `/proxy/twitch/`
(the image route never served jtvnw.net). `/config` lists `channelMeta`.
lib-2 (12-11): `/x/feed` also learns `membersOnly` from the channel
listing's "Members only" badge (both YouTube page shapes, vendored
rustypipe patch); a badge fills only an unknown flag, a player answer
wins. Optional `[feed] check_new_items` (off; `check_rate_per_hour` 120)
fetches new videos once in the background. `/config` lists `itemFlags`.
lib-1 (12-11): media-server feed flags. `/x/feed` reports `membersOnly` /
`ageRestricted` once known (learned from every upstream YouTube player
answer, stored in `item_flags`); `/x/streams/youtube` says `false` for a
video that played. Playback errors carry a `reason` (`age_restricted`,
`members_only`, `private`, `removed`, `geo_blocked`, `offline`,
`unavailable`); the `/x/` routes answer 403/404/503 for them, Piped
`/streams` keeps its status. Design and integration guide: 12-10
(`docs/design-library-extensions.md`).
prefs-1..4 (12-09): Settings has a Preferences section (per account):
default quality, codec, buffer, subtitles, autoplay next, theme, feed
defaults and collapsed watch-page sections; quality, subtitle and autoplay
changes made in the player stick. Subtitles now work in the web player and
through the proxy for every client (they never loaded before).
live-badge-1 (12-08): YouTube cards in search, channel pages and related
videos show LIVE for streams that are live now; the chat replay panel and
the volume toggle no longer vanish when a video comes from the database
cache.
watch-signed-in-1 (12-08): a viewer with stored YouTube cookies can open a
video YouTube bot-checks (the watch page now retries as them).
age-message-1 (12-08): age-restricted videos say plainly that they cannot
play here (with a "Watch on YouTube" link) instead of "try again"; private
or removed videos show YouTube's reason.
live-signin-1/2 (12-08): sign-in checks run on the helper from a private
secrets folder (`server/tests/live_signin.rs`); YouTube sign-in verified
with a throwaway account. Signed-in fetches now use the desktop web client
(the mobile one kept the age wall).
yt-sabr-4d (12-06, cloud session; live runs on the MacBook VM): web-client
SABR plays end to end with botguard — `net_sabr_http_end_to_end` passes for
MWEB (VP9 360p) and desktop (VP9 up to 2160p), Opus audio: manifest,
inits, segments, range, seek. Fixes: format pinning + cold-start adoption, field 2 limited to
initialized formats, SABR context echo (57/59, desktop), drive deferral,
and a stream waiter that spun after its first wake-up and starved the
session. Default playback (plain /streams, byte-range /x/dash,
`prefer_sabr` off) is unchanged.
yt-patch-1, yt-auth-1, yt-auth-2 (12-06): a per-user YouTube cookie can
be stored encrypted (`youtube_accounts`, bound to the user) and ride on a
single fetch (rustypipe patch 11; `Extractor::streams_with_credentials`),
isolated from shared caches and the shared circuit breaker. Not wired
into config or routes yet.
yt-auth-3, yt-auth-4 (12-06): users can paste, test and remove their own
YouTube cookies (`/x/youtube/cookies`, `/ui/settings`); the web UI's
`/x/dash` retries a guest-walled video once as the signed-in viewer
through their own SABR stream. Piped `/streams` stays anonymous.
sabr-browser-1 (12-06): the web player plays and seeks SABR in a real
(headless) browser for both web clients; the solved player is shared per
player version (rustypipe patch 12).
clips-1 (12-06): `GET /clips/{id}` built — no Piped route is missing now.
admin-metrics-1 (12-07): admins get an instance overview at /ui/admin
(linked from Settings) and /x/admin/overview.
player-extras-3 (12-07): "Normalize volume" on loud videos (YouTube's
loudness value, applied through Web Audio).
player-extras-2 (12-07): storyboard frames while seeking; in-page updates
(transcript, save form, comment replies) no longer pull the video into
the mini-player.
player-extras-1 (12-07): a sleep timer and an "Audio only" switch under the
player.
youtube-chat-3 (12-07): finished live streams show a "Chat replay" panel on
the watch page that follows the video.
rich-text-1 (12-07): descriptions and comments now render their line breaks
and links (they showed raw HTML tags before); timestamps jump in place.
twitch-adfree-1 (12-07): optional ad-free Twitch viewing — a user can store
their Twitch session token in Settings (checked with Twitch, sealed); live
playback they start is requested as their account. Warning text is a
draft; not yet tried with a real account.
sub-groups-1 (12-06): subscription groups in the web UI (Subscriptions →
Subscription groups) and a group chooser on the feed.
audio-download-1 (12-06): "Download audio" on the watch page
(`/x/download/{id}/audio`, the original track's AAC as `.m4a`).
transcript-1 (12-06): captioned videos have a "Transcript" section on the
watch page (click a line to jump there); `/x/transcript/{id}` for clients.
twitch-send-2 (12-06): viewers can link their Twitch account in Settings
and write in Twitch chats from the channel page (needs `[twitch]
token_key`; not yet tried against real Twitch).
youtube-chat-2 (12-06): live YouTube videos show a read-only chat panel
on the watch page (`/x/chat/youtube/{id}`, one shared poller per video).
web-playlists-1 (12-06): own playlists in the web UI — list and create at
`/ui/playlists`, "Save to playlist" on the watch page, rename, describe,
delete and remove videos on the playlist page.
## Next
Android app: api-app-1 (A1, A8, G4). The app session works on `Plex` through
labelled Docker images (docs/android/TOOLING.md).
Owner: decide whether IOS/MWEB redirects should also keep the target's
query (sabr-wire.md "Browser behaviour").
Owner's server: enable `[youtube.keeper]` and re-save cookies from a
private window.
Owner's server: after updating, watch the attestor log lines (timeouts
should stop) and play jnKVe2eIlGo past a few minutes. BBB's own SABR
session lacks audio for unknown reasons (falls back; not investigated).
Owner test-installs from docs/INSTALL.md on a separate machine; fix what
they report. UX review list done. Not done: SponsorBlock segments drawn on the seek bar
itself (the player uses the browser's native controls, which can't be
drawn on; the bar under the video plus the legend stands in). Not done: hiding
"Sign in" on a no-accounts instance; `layout()` has no state and 32 call
sites, and web has no tokio for a task-local (the page behind the link
explains).
SABR: watch it in daily use (the owner's config needs `[proxy.sabr] prefer
= true` and botguard to use it); then decide the `prefer_sabr` default.
Media-server extensions complete and answered. Pre-existing: the vendored rustypipe
test `image_view_ol_deserializes_mixed_overlay_shapes` fails (also before
lib-2; vendor tests are outside the suites).
Twitch live checks deferred by the owner (12-09). The cloud address was
blocked by YouTube on 12-09 (403 on search): browser checks ran on the
helper instead (14 → 15 checks, all passing). Candidate follow-ups:
`prefer_sabr` default after a while in use; LIVE badges for YouTube items
in the subscription feed.
