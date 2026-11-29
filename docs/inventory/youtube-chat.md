# YouTube live chat (source layer only)

Status: youtube-chat-1 — anonymous read-only live chat **and chat replay**
reader in `crates/sources/src/youtube_chat/`, producing the same
`model::chat` events as the Twitch reader. No routes, no hub wiring, no UI
yet (youtube-chat-2 adds `/x/chat/youtube/{videoId}` + the watch-page
panel). Nothing YouTube-chat related reaches the Piped-compatible API.

## Flow (verified against the live endpoints, Nov 2026)

- Live bootstrap: `GET /live_chat?v=<id>` → `ytInitialData` → (recursively
  located) `liveChatRenderer`: seed `actions` + `continuations[0]
  .invalidationContinuationData {continuation, timeoutMs}`.
- Live poll: `POST youtubei/v1/live_chat/get_live_chat?prettyPrint=false`
  with `{context, continuation}` → `continuationContents
  .liveChatContinuation.actions` (deltas only — empty is normal) + next
  token. No `key` param is needed with the WEB client context.
- Replay bootstrap: `GET /watch?v=<id>` → `liveChatRenderer` with a
  `reloadContinuationData` token; poll `get_live_chat_replay` with
  `{continuation, currentPlayerState:{playerOffsetMs}}` — the offset is
  sent on the first poll only (0 = start), the replay token carries the
  position afterwards. Actions arrive wrapped in `replayChatItemAction`;
  the loop unwraps them. Next token: `liveChatReplayContinuationData`
  (`timeUntilLastMessageMsec` as the poll delay).
- `playerSeekContinuationData` is deliberately ignored: sequential reading
  never seeks.
- Anonymity: no account, no cookies except the consent dismissal
  (`SOCS=CAISAiAD`), fixed WEB client context (`hl=en gl=US DESKTOP`,
  version pinned in `transport.rs`); the page's `visitorData` is captured
  and echoed in the poll context. 404 → `NotFound`, 403/429 → `Throttled`.

## Renderer → event map (`parse.rs`, pure `parse_actions`)

- `liveChatTextMessageRenderer` → `Message` (login = display name minus
  leading `@`, lowercased; `color`/`reply_to` always `None` — anonymous
  innertube carries neither).
- `liveChatPaidMessageRenderer` (Super Chat) → `Notice{Other}` with
  `"AMOUNT: body"`.
- `liveChatMembershipItemRenderer` → `Notice{Sub}`.
- `liveChatSponsorshipsGiftPurchaseAnnouncementRenderer` →
  `Notice{SubGift}`; gift **redemptions** → `None` (no user attribution
  in the anonymous payload worth showing).
- `removeChatItemAction` → `ClearMsg{message_id}`;
  `markChatItemsByAuthorAsDeletedAction` → `ClearChat{login}` where
  `login` is YouTube's external **channel id** (all it gives).
- Skipped on purpose: ticker paid/sponsor items (they mirror the
  standalone items), `liveChatViewerEngagementMessageRenderer` (channel
  promos), `liveChatPlaceholderItemRenderer`, `messageRenderer` (used for
  error classification only).
- Badges: `iconType` OWNER/MODERATOR/MEMBER/VERIFIED + custom thumbnails
  (→ `member`), version always `"1"`. Poll deltas omit `authorBadges`
  entirely (seeds carry them) — both shapes parse.
- Custom emoji and Unicode emoji become `ChatEmote` ranges with the
  placeholder text (`:shortcut:` / `:emoji_id:`) spliced into the text.
  `ChatEmote.url` (new optional model field) carries the direct image,
  but **only** from the allowlist `fonts.gstatic.com`, `www.gstatic.com`,
  `i.ytimg.com`, `yt3.ggpht.com` — other hosts yield `url: None`.

## Limits and loop behaviour (`stream.rs`)

- `MIN_POLL_MS`=500, `MAX_POLL_MS`=10_000 (clamped inside `Continuation`),
  `DEFAULT_POLL_MS`=4000 when `timeoutMs` is missing,
  `MAX_ACTIONS_PER_POLL`=100, `EVENT_BUFFER`=256, `MAX_SEEN_IDS`=4096
  (dedupe set reset at the cap).
- Dedupe by message id / cleared-message id / `author:<channelId>`;
  repeated seed messages in the first delta are dropped.
- End of stream: no next continuation → `Disconnected{reason:"stream
  ended"}` and the loop exits; a poll failure → `Disconnected` with the
  error text. No `ChatEvent` variant was added for "ended": the hub's
  `_ => {}` catch-all and its Disconnected-closes-the-room behaviour
  already express it.
- Handle = `YoutubeChat` (same shape as `TwitchChat`): `next_event()`,
  `close()`, Drop aborts the poll task.

## Errors (`YoutubeChatError`)

`InvalidVideoId` (validated locally: exactly 11 `[A-Za-z0-9_-]`),
`NotFound`, `ChatDisabled` / `MembersOnly` (classified from the page's own
`messageRenderer` text: "turned off"/"disabled"/"unavailable" vs
"member"), `NotLive` (live open on a non-live video), `NoReplay` (replay
open on a live/chatless video), `Throttled`, `Other`. `From` maps onto
`SourceError` like the other sources.

## Tests

`parse.rs` (inline JSON fixtures trimmed from real captures), `transport.rs`
(ytInitialData/visitorData extraction), `stream.rs` (fake transport:
dedupe, seed-repeat suppression, failure→Disconnected, replay endpoint +
first-poll-only offset, clamp, drop-stops-loop), `client.rs` (id
validation, renderer lookup, classifier) + `net_youtube_chat_live_join`
and `net_youtube_chat_replay` (find candidates via innertube search at run
time; skip with a printed message when nothing is live / replayable).
