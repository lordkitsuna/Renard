# YouTube per-user sign-in + SABR — research and plan (yt-research-1, 2026-11-30)

## Summary for the owner

**What works today.** Anonymous playback is healthy. Our extractor's first client
(IOS) returns plain, signed adaptive stream URLs for normal videos and live
streams, and those URLs actually serve bytes (verified with 1 KiB range
requests from this server on 2026-11-30). The canary in DECISIONS.md
("plain adaptive streams disappear") is **not close to firing** for our
primary path. Two warning signs, though: our second client (TVHTML5) is
already bot-checked for anonymous users ("Sign in to confirm you're not a
bot"), and YouTube now sends a SABR endpoint (`serverAbrStreamingUrl`)
alongside the plain URLs even to the IOS client — so SABR is arriving in
our responses already, we just ignore it. yt-dlp's current docs say the
`web` client gets *only* SABR formats, so the plain-URL path we rely on is
the exception, not the rule.

**What is needed.**
*Per-user sign-in (goal A):* rustypipe supports YouTube cookies and OAuth,
but only as **one client-wide credential** — our design needs per-user,
per-request credentials. That needs a small vendor patch plus new tables,
routes, UI, and fallback/cache-isolation logic. Public status: YouTube's
OAuth device-code login **no longer works** (yt-dlp wiki, since mid-2025), so
cookies are the only viable per-user mechanism. Everything for goal A is
doable **with no new dependencies**.
*SABR (goal B):* the protocol is fully understood (PipePipe's package is a
clean reference; ~2.5 k lines of Java for the whole thing, and it hand-rolls
both the protobuf encoding and the UMP framing with **no protobuf library**).
We can implement it server-side in Rust with **no new dependency** (a small
hand-written wire codec, like we already do for playlist continuation
tokens), or with `prost` if the owner prefers generated message types.
Serving it through `/x/dash` and our proxy URL scheme is straightforward but
is the largest chunk.

**Recommended order and rough sizes** (one session/commit each):
1. `yt-auth-1` credential plumbing through the traits (½–1 day)
2. `yt-auth-2` encrypted cookie storage + migration (½ day)
3. `yt-auth-3` settings UI + routes + "Test my cookies" (1 day)
4. `yt-auth-4` fallback logic + cache isolation (1 day)
5. `yt-sabr-1` SABR wire codec + unit tests (1 day)
6. `yt-sabr-2` SABR session driver (1–2 days)
7. `yt-sabr-3` serve SABR through /x/dash + proxy (1–2 days)
8. `yt-sabr-4` (optional) PO tokens via external botguard binary — only if
   the canary fires or we want the WEB client.
Vendor patches (`yt-patch-1` per-call credentials, `yt-patch-2` expose SABR
fields) slot in before 4 and 6 respectively.

**Decisions needed from the owner:**
1. Approve the DB schema (`yt_accounts` table, step 2).
2. SABR message codec: hand-written (no new dependency, recommended) or add
   `prost` + a checked-in `.proto`.
3. Whether "Test my cookies" may make a real player request to YouTube per
   user click (cheap, but it is an outbound request tied to that user).
4. PO tokens are deliberately **out** until the canary fires or age-restrict
   fallback needs them — confirm.
5. Cookie export guidance/UI wording (ban risk text included below) — owner
   approval before shipping the settings page.

---

## 1. SABR reality check (real anonymous calls, this server, 2026-11-30)

Method: replicated vendor/rustypipe's exact client contexts and headers
(`vendor/rustypipe/src/client/mod.rs` client table: context, headers,
user-agent, consent cookie) and POSTed to the innertube `player` endpoint.
Videos: a normal video (`jNQXAC9IVRw`, 19 s), a currently-live news stream
(`Cmfjpbm1NwM`, `isLiveContent: true` at test time), and a short: the
normal video used *is* short-form (18–19 s vertical); the search API did not
surface a separate short id, and structurally shorts are ordinary videos.
Raw JSON saved at check time under `.agent-tmp/sabr-check/` (throwaway).

| Client | normal video | live | media Range (bytes=0-1023) | SABR present |
|---|---|---|---|---|
| IOS (our 1st client) | OK, 16 adaptive formats, all with signed URLs | OK, 14 adaptive + hlsManifestUrl | **206, 1 KiB served** | `streamingData.serverAbrStreamingUrl` present *as well* |
| TVHTML5 (our 2nd client) | **LOGIN_REQUIRED "Sign in to confirm you're not a bot"** | same | — | no formats at all |
| WEB (desktop, not in our order) | UNPLAYABLE "The page needs to be reloaded." | same | — | no formats |
| MWEB (not in our order) | UNPLAYABLE "The page needs to be reloaded." | same | — | no formats |
| ANDROID (unused; GAPIS without key) | HTTP 400 | same | — | — |

Notes:
- rustypipe's client order without botguard/auth is `[Ios, Tv]`
  (`vendor/rustypipe/src/client/player.rs:247`), so today every extraction is
  served by IOS; TVHTML5's bot check is currently masked. If IOS ever
  degrades, our second client is already dead for anonymous users.
- Signed URLs carry `sig`/`lsig` params; range requests work; nothing
  indicated bot-check on the media servers.
- Age-restricted content was not probed (would need a valid known-restricted
  id; per yt-dlp docs it is the classic cookie-required case).

**Canary verdict:** far from firing. Plain adaptive URLs on our primary
client are intact and serveable. But (a) the second client is already lost
to the bot wall, (b) SABR config is already embedded in the IOS response
(ready to be picked up by a vendor patch), and (c) yt-dlp (rev 2026-07-12)
documents `web` as SABR-only and `tv` as "only SABR formats available in
some cases" — the trend is established. Keep the canary test; no need to
prioritise SABR beyond groundwork.

## 2. SABR, as needed to implement it server-side

Reference read: PipePipeExtractor (GPL-3.0), package
`extractor/src/main/java/org/schabi/newpipe/extractor/services/youtube/sabr`
(24 files, ~235 KB Java incl. two generated classes), plus its docs at
priveetee.github.io/Docs-PipePipe. **Nothing was ported in this step.**
License note: PipePipe is GPL-3.0, rustpiped is AGPL-3.0-or-later —
compatible; any port must keep the notices and credit PipePipe.

### 2.1 Session flow

1. Get the player response (rustypipe) → `streamingData.serverAbrStreamingUrl`
   + `playerConfig` `videoPlaybackUstreamerConfig` (base64url blob echoed
   back) + per-format `itag/lastModified/xtags/initRange` and segment
   indices. (Our `model::Streams` already has placeholder fields for both
   SABR values — `crates/model/src/streams.rs:83,86` — always null today
   because rustypipe 0.11.4 does not parse them.)
2. First request: **POST** to the SABR URL with query params
   `alr=yes`, `cpn=<content play nonce>`, `rn=<request number, from 0>`;
   `Content-Type: application/x-protobuf`, `Accept: application/vnd.yt-ump`.
   Body = `VideoPlaybackAbrRequest` (see 2.3).
3. Response is a **UMP stream** (see 2.2). Initial response carries format
   initialization metadata (`FORMAT_INITIALIZATION_METADATA`, type 42),
   then interleaved media for the chosen formats
   (`MEDIA_HEADER` 20 → `MEDIA` 21 → `MEDIA_END` 22 per segment, media part
   payloads prefixed by a 1-byte header id), control parts between them:
   `NEXT_REQUEST_POLICY` (35: `backoffMs` f4, `playbackCookie` f7),
   `STREAM_PROTECTION_STATUS` (58), `SABR_REDIRECT` (43), `SABR_ERROR`,
   `SABR_CONTEXT_UPDATE`, `LIVE_METADATA`.
4. Follow-up requests: same POST with the same URL params but incremented
   `rn`, echoing the continuity token from `NEXT_REQUEST_POLICY`, the
   updated `clientAbrState` (player time, buffered ranges) — the server
   pushes the next window of segments and holds the request open
   (long-poll) until it has more data. This is a **push** protocol: a client
   never requests byte ranges of a media file; it states its buffer and the
   server streams what it needs.
5. Init segments are fetched separately as plain **range GETs** against the
   format's `initUrl` (with `pot=` query param when a PO token exists) —
   exactly the kind of request our proxy already forwards.

### 2.2 UMP framing (exact, from PipePipe's `UmpReader.java`)

Sequence of parts: `[type: compact-int][size: compact-int][payload]`.
Compact int is **not** protobuf varint: `<128` = 1 byte; `<192` =
`(b&0x3f) + 64*next`; `<224` = `(b&0x1f) + 32*(2 LE bytes)`; `<240` =
`(b&0x0f) + 16*(3 LE bytes)`; else `1 + 4 LE bytes` (little-endian).
Inside length-delimited payloads, protobuf *does* use standard varint
tags/wire types (0/1/2/5). PipePipe reads parts one at a time to keep peak
memory at one part (a 4K window is 50–150 MB otherwise).

### 2.3 Messages and fields we must encode/decode

Request `VideoPlaybackAbrRequest` (built with a ~340-line hand-rolled
protobuf writer — `SabrProto.java`; no protobuf runtime, no `.proto` files
in PipePipeExtractor for SABR):
- `streamerContext` msg: `clientInfo` f1 (clientType f16=2 MWEB,
  clientVersion f17, hl f21, gl f22), `poToken` bytes f2 (optional),
  `playbackCookie` bytes f3, active SABR contexts f5, unsent context types f6.
- `preferredPlayerSettings`/formats: audio format id f16, video format id f17
  (format id = itag/lastModified/xtags sub-message).
- `clientAbrState` f?: width f18, height f19, resolution f21,
  bandwidthEstimate f23, `playerTimeMs` f28, visibility f34 (1=visible),
  playbackRate f35 float, enabledTrackTypes f40, DRC f46, buffered ranges
  (itag+lastModified+startMs/durationMs per range), audio track id f69,
  byte-budget hints f74/f75.
- plus `activeStreamers` (per chosen format: itag, init header id…) and the
  `videoPlaybackUstreamerConfig` echo.

Response side needs: `SabrMediaHeader` (f1 headerId, f2 videoId, f3 itag,
f4 lastModified, f5 xtags, f6 startByteRange, f7 compression,
f8 initSegmentFlag, f9 sequenceNumber, f10 bitrateBps, f11 startMs,
f12 durationMs) — PipePipe carries 2 small "generated" classes plus a
timeline/index parser (`SabrMp4SegmentIndexParser`/
`SabrWebmSegmentIndexParser`) that turns `indexRange`-style sidx data into
segment boundaries for seek mapping.

### 2.4 Session state (from `YoutubeSabrSession.java`)

requestNumber counter; current SABR host (rotated on `SABR_REDIRECT`,
max 3 redirects/session); playbackCookie (opaque, echo it back); active
SABR contexts map; backoff deadline from `NEXT_REQUEST_POLICY` (reject
backoff > 30 000 ms); consecutive-empty-media and
consecutive-attestation-pending counters (max 3 each → give up);
format timeline with per-sequence startMs/duration for seeks; buffered-range
bookkeeping.

### 2.5 PO token's role in SABR

- Where: `streamerContext.poToken` (f2) and as `pot=` query param on init
  range GETs. `STREAM_PROTECTION_STATUS` rawStatus 1=ok, 2=pending
  attestation, 3=protected → media stops until a valid token arrives.
- Per PipePipe's docs: **non-protected streams play without a PO token**;
  protection only triggers on some content/sessions.
- PipePipeExtractor does **not** mint tokens: the PO token is passed in from
  the app layer (`YoutubeSabrInfo.poToken`, nullable); the init-range fetch
  hard-fails without one. In PipePipe the token ultimately comes from an
  attestation path outside the extractor (unverified in detail: how the app
  obtains it).
- rustypipe already has PO plumbing: an optional external
  `rustypipe-botguard` binary (ThetaDev, codeberg) auto-detected on PATH;
  with it, `Desktop`/`Mobile` clients get `serviceIntegrityDimensions` in
  the player body and session/content PO tokens.
- yt-dlp PO guide (rev 2026-07-12): tokens are minted by BotGuard
  (web)/DroidGuard/iOSGuard per platform, content-bound (usually to the
  video id), lifetime possibly ~12 h. Minting requires running the real
  BotGuard bytecode (browser/node sidecar) — we never run BotGuard in
  viewers' browsers (DECISIONS), so any PO plan = a server-side sidecar
  process, out of scope until the canary fires.

### 2.6 Failure modes

Wrong/absent content-type (not `application/vnd.yt-ump`) → protocol error;
truncated parts → protocol error; `RELOAD_PLAYER_RESPONSE` part → must refetch
the player response; `SABR_ERROR` part carries a server error; redirect
limit 3; backoff > 30 s rejected; empty-media × 3 → fail over; protection
status 3 without token → fail over (to plain URLs if present, else error).

### 2.7 Implementation size and dependency

PipePipe's whole SABR package is 24 files / ~235 KB Java, of which the
framing+proto core is ~620 lines. A faithful Rust port of what we need
(UMP reader, proto mini-codec, request builder, session state machine,
timeline) is plausibly **1 200–1 800 lines of Rust + tests**, 3 sub-steps.
**prost is NOT needed**: PipePipe proves the message set is small enough to
hand-code, and we already hand-build protobuf in tree (PATCHES.md patch 1
continuation tokens). If the owner prefers schema-generated types, the new
dependency would be `prost` (+ `prost-derive`, build-time `prost-build` or
checked-in generated code) — plus we would have to write our own `.proto`
files anyway since PipePipe has none. Recommendation: hand-written codec,
no new dependency; keep prost as a documented fallback if the message set
grows.

## 3. Auth research

### 3.1 What vendor/rustypipe supports today (all client-wide, not per-request)

- **Cookie** (`user_auth_set_cookie` raw Cookie header string, or
  `user_auth_set_cookie_txt` Netscape file): stored in one `RwLock` slot in
  the client cache and persisted to `storage_dir`. Sent only to web-type
  clients (WEB/MWEB/WEB_REMIX): the full cookie string + `Authorization:
  SAPISIDHASH <ts>_<sha1(ts + " " + SAPISID + " " + origin)>` +
  `X-Goog-AuthUser`/`X-Goog-PageId` session headers
  (`client/mod.rs:2140-2160, 2164-2181`). rustypipe's own doc: *"YouTube
  rotates cookies every few minutes… log in using Incognito mode, get the
  cookies from the devtools and then close the page."*
- **OAuth device code** (`user_auth_get_code` →
  `www.youtube.com/o/oauth2/device/code`; `user_auth_login`/
  `user_auth_wait_for_login` polls `o/oauth2/token`; refresh on expiry;
  `user_auth_logout` revokes). The Bearer token is sent **only on the TV
  client** (`client/mod.rs:2148-2152`). One token slot, client-wide,
  persisted.
- **IOS/ANDROID clients get no credential at all** (auth is applied only to
  `is_web()` or Tv). Consequence: since our order is `[Ios, Tv]`, cookie
  auth effectively re-enables the TV path (as an authenticated TV client)
  and web paths, while IOS stays anonymous.
- `opts.auth` is a global client option. `player_from_clients`
  (`player.rs:98-140`) already auto-retries the whole client list as
  *authenticated* when an error maps to `use_login()`
  (= AgeRestricted | IpBan; `error.rs:266`), but there is **no way to pass
  credentials per call** — one user's cookie would be every user's cookie.

### 3.2 Smallest vendor patch for per-call credentials (PATCHES.md style)

Patch "per-call credentials": in `RustyPipeQuery` add
`with_auth(Option<AuthCookie>, Option<String /*bearer*/>) -> Self` that
clones the query (it is already `Cow`-cloneable, `player.rs:108`) storing
`auth: Option<bool>`, `auth_cookie_override: Option<AuthCookie>`,
`auth_token_override: Option<String>`; `request_builder` (mod.rs:2140ff)
prefers overrides over the cache slots; `auth_enabled()` consults
overrides when present. ~60–80 lines across `client/mod.rs` + `player.rs`,
no API breakage for existing calls (existing global behaviour unchanged).
This lets us keep one `RustyPipe` (one rate/caches identity, per DECISIONS)
while passing each user's cookie on their own request. (Alternative,
rejected: one `RustyPipe` per user — would multiply caches/rate-limiter
identities and break the "one stable client identity" decision.)

### 3.3 OAuth device-code status (2026)

**Not viable.** yt-dlp wiki "Logging in with OAuth" (page rev 2025-06-11,
fetched 2026-11-30): *"Due to new restrictions enacted by YouTube, logging
in with OAuth no longer works with yt-dlp. You should use cookies instead."*
Google's TV/limited-input device flow spec still exists (public docs), and
some apps reportedly still use it — **unverified** whether YouTube's
device-code endpoint works for anyone in 2026; treat as dead for our
purposes. rustypipe's OAuth code may rot accordingly; cookies carry goal A.

### 3.4 Cookie hygiene (for the settings UI help text)

- Export from **incognito**: new private window → log in → open only
  `https://www.youtube.com/robots.txt` → export `youtube.com` cookies with a
  "Get cookies.txt LOCALLY"-type extension → **close the window and never
  reopen that session** (yt-dlp wiki, "Exporting YouTube cookies").
  Rationale: YouTube rotates `__Secure-1PSIDTS`/`__Secure-3PSIDTS` (via
  `accounts.youtube.com/RotateCookies`) on every browser visit; reusing the
  browser session invalidates the exported jar. rustypipe says the same.
- Names that matter: `SID`/`__Secure-1PSID`/`__Secure-3PSID` (session),
  `SAPISID`+`__Secure-1PAPISID`/`__Secure-3PAPISID` (SAPISIDHASH — required
  for web-client auth, see `sapisidhash_header`), `HSID`/`SSID`/`APISID`,
  `SIDCC`/`__Secure-1PSIDCC`/`__Secure-3PSIDCC` (trust),
  `LOGIN_INFO`, `PREF` (UI prefs), rotated `__Secure-1PSIDTS`/`__Secure-3PSIDTS`
  (include them but expect staleness), `VISITOR_INFO1_LIVE`/`YSC`
  (guest-level, harmless). (Community-sourced lists; individual necessity
  unverified — we store the whole jar and pass it through verbatim, so the
  list is informational.)
- Storage: whole jar encrypted at rest with the existing AES-256-GCM
  envelope (`crates/db/src/token_crypto.rs`, domain-separated key
  derivation, like Twitch tokens). Never log it; never echo it in API
  responses; per-user only (row keyed by user id).
- Rotation/staleness: expect a jar to die (password change, Google
  "unusual activity", session revocation). UI must show last-test status and
  offer re-upload; "Test my cookies" gives a definitive answer.
- **Ban-risk text (draft, for the UI):** *"Using your own YouTube account
  with this server means requests to YouTube are made **as you**. YouTube
  may throttle or temporarily/permanently restrict your account for
  automated access, especially with heavy use. Use a dedicated/throwaway
  account if you can, keep usage modest, and remove your cookies here at
  any time. Never upload cookies for an account you care about keeping."*
  (yt-dlp wiki carries the same warning.)
- Rate context (yt-dlp wiki): guest ≈ 300 videos/h per IP; account ≈
  2000/h — per-user cookies also spread our household's rate budget.

## 4. Design and sub-step split

Cross-cutting rules for all steps: cookies never enter logs (tracing
fields carry only presence flags/lengths), never enter the shared
extractor caches, and the background refresher never receives them.

### yt-auth-1 — per-call credentials through the traits
Scope: a `Credentials` (opaque newtype holding a cookie jar string; `Debug`
impl redacts) in `model` (or `extractor`); `Extractor::streams` grows a
credential parameter (`Option<&Credentials>`) through
`rusty_pipe_extractor.rs` → `rate_limited_extractor` → `cached_extractor`
(cache key unchanged: creds are only honoured when the cached anonymous
entry misses); `Source::playback` likewise via the `Item`/context plumbing
in `crates/sources/src/youtube.rs`. Default: `None` = anonymous, all call
sites compile without behaviour change. Tests: trait-level unit tests with
the existing fake extractor; `streams_credential_none` behaviour identical.
Files: `crates/extractor/src/*`, `crates/sources/src/*`, `crates/api` call
sites. Deps: none. Approval: none (internal API).

**Done 2026-12-06 (yt-auth-1).** Shape differs from the sketch: a NEW
method `Extractor::streams_with_credentials(&VideoId, &Credentials)` instead
of a parameter on `streams` (34 trait impls, mostly test fakes, stay
untouched; the default refuses with `CredentialsUnsupported`). The cache
layer forwards it uncached in both directions; the rate layer guards it;
`RustyPipeExtractor` fetches player + details with the cookie on
`[Desktop, Mobile]` and maps login rejections to `CredentialsRejected`
(rustypipe's `NoLogin` would otherwise count as a throttle). `Source` is
unchanged: no route calls `Source::playback` yet. Open for yt-auth-4:
browser-client responses are often SABR-only (no plain URLs), so a
signed-in fallback may have to serve through the SABR path. Not yet
verified with a real account.

### yt-auth-2 — encrypted per-user cookie storage + migration
Scope: migration `2026xxxx_yt_accounts.sql`:
`yt_accounts(user_id uuid PK REFERENCES users, service text DEFAULT 'youtube', cookie_blob bytea NOT NULL, updated_at timestamptz, last_test_at timestamptz, last_test_ok bool)`;
`crates/db/src/yt_accounts.rs` mirroring `twitch_accounts.rs`
(upsert/get/delete; `TokenKey::derive(secret, "youtube-cookie:<user>")`
envelope via existing `token_crypto`). Tests: db harness round-trip +
wrong-key failure + redaction. Files: `crates/db/*`. Deps: none.
Approval: **schema**.

**Done 2026-12-06 (yt-auth-2).** Owner approved a simplified schema:
`youtube_accounts(user_id PK → users ON DELETE CASCADE, cookie_blob,
updated_at, last_test_at, last_test_result text CHECK in working /
bot_check / expired / invalid)` — no `service` column, a four-way result
instead of a bool. Key: `TokenKey::derive(secret,
YOUTUBE_COOKIE_KEY_DOMAIN)` (one instance key, domain-separated from
Twitch); instead of a per-user key, each envelope carries the owner's user
id as GCM associated data (`encrypt_bound`), so a blob moved to another
row does not open. Storing a new cookie clears the old test result. Not
yet wired to config or routes (yt-auth-3 picks the secret source).

### yt-auth-3 — settings UI + routes + "Test my cookies"
Scope: `POST/DELETE /x/youtube/cookies` (paste Netscape `cookies.txt` or
raw `Cookie:` header; validate: parse names, require at least
`SAPISID`+one `*PSID`, size cap e.g. 32 KiB, reject pre-expired), status
`GET` (never returns the jar), "Test my cookies" = one anonymous-vs-cookie
player call for a fixed public video through yt-auth-1's credential path,
mapping result → `working / bot-check / expired / invalid`; account
settings page + risk text (3.4). Browser smoke + route tests. Files:
`crates/api/src/*` (new `yt_account.rs`), `crates/web/src` settings page.
Deps: none. Approval: outbound test-request policy (decision 3), UI copy.

**yt-auth-3a done 2026-12-06 (API side).** Owner answers: the test makes
one real signed-in player request (fixed public video `jNQXAC9IVRw`), at
most once a minute per user; the cookie key reuses the Twitch secret under
YouTube labels; the 3.4 ban-risk text is approved as written. Verdicts:
formats → working; login rejected → expired; bot/sign-in wall or an empty
answer → bot_check; an unopenable stored envelope → invalid; throttling or
an unrelated upstream failure → error, nothing recorded. Caveat: with a
dead cookie YouTube may simply answer as for a guest (a bot wall), so
`bot_check` can also mean "no longer signed in". **3b done the same
day:** the YouTube account section of `/ui/settings` (approved warning,
status, paste / test / remove forms; shown only with a database and a
secret), on the same shared operations as the JSON routes
(`api::store_youtube_cookie` etc.).

### yt-auth-4 — fallback logic + cache isolation
Scope: in the streams path, on `ExtractError` mapped from
`use_login()`/bot-check/age-restrict (reuse rustypipe's classification via
`map_error`), retry once with the requesting user's stored credentials
(vendor patch `yt-patch-1`); cache layer records "fetched-with-credentials"
and **skips read+write** of the shared cache for those fetches (or writes
under a per-user, short-TTL namespace — recommend skip); circuit-breaker
stale-if-error still serves the last anonymous result. Tests: fake extractor
returning login-required on anonymous, OK with creds; assert no cache entry
written for the credentialed call; anonymous success path untouched.
Files: `crates/extractor/src/{rate_limited_extractor,cached_extractor}`,
`crates/sources/src/youtube.rs`, `crates/api/src/streams.rs` (or wherever
`/streams` resolves the user). Deps: none. Approval: none.

**yt-auth-4 done 2026-12-06 (web UI only, owner's choice).** `/x/dash`:
a guest wall (`ExtractError::is_login_wall`: sign-in / not-a-bot / age
phrases) on the anonymous fetch, for a signed-in viewer with stored
cookies, retries ONCE signed in and serves the answer through the viewer's
own SABR stream (`SabrServe::open_stream_signed_in`). The signed-in fetch
uses `signed_in_player_client` (always desktop WEB since 12-08: a live
run showed MWEB keeps the age wall signed in) and the SABR layer presents that same client's identity; with
botguard it resolves the cookie's session first (one youtube.com fetch,
cached in memory per exact cookie for an hour) and attaches a content PO
token. `owner_for` now also recognises the web session cookie, so a
signed-in stream is keyed to its viewer (`u{id}`), never an address
bucket. Piped `/streams` stays anonymous. Live (12-08, live-signin-1):
sign-in and unlocking verified; age-restricted SABR still gets protection
status 2 (see PLAN.md, Known gaps).

### yt-patch-1 — vendor: per-call credentials (see 3.2)
One PATCHES.md entry; `client/mod.rs`, `client/player.rs`. Tests: existing
vendor tests stay green; our own yt-auth-4 exercises it. ~1 builder day.
**Done 2026-12-06 (rustypipe patch 11).** Final API (differs from the 3.2
sketch): `client::UserAuthCookie` (opaque, redacted Debug, serde-
transparent), `RustyPipeQuery::user_auth_cookie(&cookie)` (does NOT turn
auth on by itself: combine with `.authenticated()`, or let
`player_from_clients`' login retry use it), and
`RustyPipe::user_auth_resolve_cookie` (session headers + login check, one
request). Cookie auth applies to web clients only: yt-auth-4 must retry
with a web client list, since the plain path is `[Ios, Tv]`.

### yt-sabr-1 — SABR wire codec (pure, offline)
Scope: `crates/sabr/src/{ump.rs, proto.rs, messages.rs}`: UMP compact-int
framing reader/writer, minimal protobuf reader/writer (we write only what we
encode: the request in 2.3; response side parse the 2 headers + control
parts), field-number constants, `SabrMediaHeader` decode, UMP part type
constants; unit tests against hand-built fixtures (bytes in tests) covering
compact-int boundaries (127/128/191/192/223/224/239/240) and part
interleaving. Files: new crate `crates/sabr` + workspace member. Deps:
**none** (decision 2 if owner wants prost). Approval: new crate + codec
choice.

### yt-sabr-2 — session driver
Scope: async `SabrSession` state machine (2.4): start(player response →
SABR url + config + chosen formats), pump() → segment frames into an
internal bounded queue (tokio mpsc, cap N MB), follow-up requests with
continuity/playback cookie/backoff, redirect handling, protection-status →
typed error, seek = rebuild `clientAbrState` at new playerTime and reset
timelines. Init-range GETs through our reqwest client with `pot=` passthrough.
Tests: offline tests replay canned UMP byte streams (fixture builder from
yt-sabr-1) incl. redirect, backoff, protection-3, truncated part; one
`net_sabr_live_session` ignored test doing a real anonymous MWEB SABR
session against the URL the IOS player response gives us (this also proves
the open question "does anonymous SABR work without PO token" — unverified
as of today). Files: `crates/sabr/src/session.rs`. Deps: tokio/reqwest (in
tree). Approval: the one net test.

### yt-sabr-3 — serve SABR-backed streams
Scope: when rustypipe yields only SABR (or config `prefer_sabr`), generate
the `/x/dash/{id}.mpd` from our own session timeline: each segment becomes
a `SegmentURL` pointing at `POST/GET /proxy/sabr/{sid}/{seq}` (signed like
our other proxy URLs via the existing query_hash rule). One live
`SabrSession` per (user, video) bounded session table (idle timeout, max
sessions, per-session byte cap; slow-client backpressure via the bounded
queue; disk spool only if memory proves tight — start without). Seeking:
player time from DASH segment template → `clientAbrState.playerTimeMs` +
buffered-ranges report. LibreTube `/streams` response: same DASH manifest
URL in `streams.dash` (LibreTube builds its own manifest from plain URLs,
so also expose progressive/plain formats when SABR is all we have, mark
others absent — behaviour mirrors upstream Piped's degraded case; the
server-side SABR for LibreTube clients is exactly the DECISIONS option:
clients never speak SABR). Tests: manifest golden tests; fake session
drives segment endpoints; concurrency test (two users same video → two
sessions); `net_` end-to-end behind the ignored flag. Files:
`crates/api/src/{dash_manifest.rs, sabr_proxy.rs (new), stream_urls.rs}`,
`crates/proxy/src` (session lookup), `crates/sabr`. Deps: none beyond
yt-sabr-2. Approval: none; this is the ~2-day step.

### yt-sabr-4 (optional, parked) — PO tokens
Only when the canary fires: ship `rustypipe-botguard` as an external
sidecar (config key to point at it; already auto-detected by rustypipe when
on PATH), plus its observability (snapshot file, restart on failure).
Unverified: current external maintenance status of that binary — check at
implementation time. Approval: **new external runtime component** (not a
cargo dep).

### Observability (applies to every step)
Log lines: video id, client, `has_credentials=true/false`, cookie jar
byte-length, SABR session id, request number, UMP part types — never the
jar, tokens, or signed URLs' `sig/lsig` values. "Test my cookies" returns
enum status only.

### Risk list
1. **YouTube binds PO tokens to the video session** — anonymous SABR may
   fail without a token; yt-sabr-2's net test answers this early; fallback
   = stay on the IOS plain-URL path (works today).
2. **Per-user cookies get the user's account flagged** — mitigated by
   cookies being fallback-only, modest rate, throwaway-account guidance,
   and one-click delete.
3. **Vendor drift**: rustypipe upstream evolves; our per-call-credential
   patch must be re-applied on upgrades (PATCHES.md process already covers
   this).
4. **SABR is push/long-poll**: a stalled player holding an open SABR POST
   consumes an upstream connection — hard cap on concurrent sessions and
   idle timeouts required in yt-sabr-3.
5. **Cache poisoning**: any credentialed result leaking into the shared
   cache would personalise/serve one user's data to others — yt-auth-4's
   skip-cache rule + test are mandatory.
6. **Log/URL leakage** of cookies or signed URLs via access logs — keep
   query_hash signing; strip `sig`/`lsig` from any logged URL.
7. **Shorts/age-restriction behaviour untested** (no probe possible without
   an account); revisit when the first user enables cookies.

### Doable with NO new dependency (everything except the prost option)
Credential type + trait changes, cookie crypto/storage (openssl AES-GCM
already in tree), routes/UI, fallback + cache isolation, the whole SABR
codec (hand-written, PipePipe precedent), session driver, DASH/proxy serving
(reqwest/tokio already in tree). Only `prost` (optional) and the
`rustypipe-botguard` sidecar (optional, not a crate) are new-at-all.

## 5. Licensing note

PipePipe / PipePipeExtractor are GPL-3.0 (repo `LICENSE`). rustpiped is
AGPL-3.0-or-later, which is compatible for downstream use. Nothing from
PipePipe is included in this repo (research-only reading). If a later step
ports code from PipePipe's SABR package, the ported files must retain their
copyright/license headers and the crate must carry a NOTICE crediting
PipePipe (InfinityLoop1308), with the field-number tables in 2.3 re-derived
from the ported code.

## Sources consulted
- vendor/rustypipe (0.11.4 patched): `client/mod.rs`, `client/player.rs`,
  `error.rs` (auth, clients, PO plumbing, error classes).
- PipePipeExtractor GitHub tree + raw sources (sabr package, `UmpReader`,
  `SabrProto`, `YoutubeSabrRequestHelper`, `YoutubeSabrSession`,
  `YoutubeSabrInfo`), and priveetee.github.io/Docs-PipePipe SABR pages.
- yt-dlp wiki: Extractors page (rev 2025-06-11) and PO Token Guide (rev
  2026-07-12) — fetched 2026-11-30.
- Own anonymous player-API probes, 2026-11-30 (method in §1).

## 6. Result of the yt-sabr-2 net test (2026-12-01)

`crates/sabr/tests/net_sabr_session.rs::net_sabr_session_anonymous` ran one
real anonymous session for the reference video (fresh player response, no
PO token; IOS identity first):
**anonymous SABR works without a PO token.** The endpoint answered
200 OK with `Content-Type: application/vnd.yt-ump` and the driver assembled
3 media segments (146 KB total) for the requested formats
(video 160/278/394, audio 139/249/250) in about 1.3 s; no `ProtectionPart`
appeared, so MWEB was not tried (the loop stops at the first success).
Two findings changed product code during this step:

- The live response content type is **`application/vnd.yt-ump`** (matching
  the `Accept` header from §2), not the `application/vnd.youtube.ustreamer`
  spelling documented by upstream for media payloads. The driver now accepts
  both spellings (`ACCEPT_CONTENT_TYPE` + `USTREAMER_CONTENT_TYPE`).
- No `FormatInitialization` part arrived in the observed window: init
  handling must stay optional, exactly as implemented.

The answer is identity-independent as far as this test goes; it does not
prove the `internal_client_name` numbers (UNVERIFIED note in
`docs/inventory/sabr-wire.md`).
