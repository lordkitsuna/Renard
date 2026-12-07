# PROGRESS

## State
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
Owner live checks: the signed-in YouTube path (throwaway-account cookies
on a test instance; botguard on, from the MacBook) and Twitch chat
sending (link a throwaway Twitch account in Settings, send one message)
and ad-free viewing (paste that account's session token, watch a channel
it subscribes to); confirm or change the ad-free warning wording. Open UI gaps vs Piped
(need the owner's direction): player/UI preferences. Candidate follow-ups: `prefer_sabr` default
after a while in use; a SABR check in the regular browser smoke test (needs
a SABR-capable egress).
