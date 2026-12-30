# Inventory: DB

7 entities, 34 column rows (JPA, `reference/Piped-Backend/src/main/java/me/kavin/piped/utils/obj/db/`):

| entity | table | column | java type | constraints/relations |
|--------|-------|--------|-----------|----------------------|
| User | users | id | long | @Id, @GeneratedValue(IDENTITY) |
| User | users | username | String | unique, length=24, index username_idx |
| User | users | password | String | text |
| User | users | session_id | String | length=36, index users_session_id_idx |
| User | users_subscribed (ElementCollection) | channel | String | length=30, not null, index on subscriber+channel |
| User | (OneToMany playlists) | — | Set\<Playlist\> | mappedBy=owner, cascade=ALL |
| Playlist | playlists | id | long | @Id, IDENTITY |
| Playlist | playlists | playlist_id | UUID | unique, not null, UUID generator, index |
| Playlist | playlists | name | String | length=200 |
| Playlist | playlists | short_description | String | length=100 |
| Playlist | playlists | thumbnail | String | length=300 |
| Playlist | playlists | owner | User | @ManyToOne LAZY, FK, not null, index |
| Playlist | playlists_videos_ids (collection table) | videos | List\<PlaylistVideo\> | @ManyToMany, @OrderColumn videos_order |
| PlaylistVideo | playlist_videos | id | String | @Id, unique, length=16, not null, index |
| PlaylistVideo | playlist_videos | title | String | length=120 |
| PlaylistVideo | playlist_videos | duration | long | |
| PlaylistVideo | playlist_videos | thumbnail | String | length=400 |
| PlaylistVideo | playlist_videos | uploader_id | Channel | @ManyToOne LAZY, FK, not null, index |
| Channel | channels | uploader_id | String | @Id, unique, length=30, not null, index |
| Channel | channels | uploader | String | length=100 |
| Channel | channels | uploader_avatar | String | length=150 |
| Channel | channels | verified | boolean | |
| PubSub | pubsub | id | String | @Id, unique, length=24, index |
| PubSub | pubsub | subbed_at | long | index |
| Video | videos | id | String | @Id, unique, length=16, not null, index |
| Video | videos | title | String | length=120 |
| Video | videos | views | long | |
| Video | videos | duration | long | |
| Video | videos | uploaded | long | index video_uploaded_idx |
| Video | videos | thumbnail | String | length=400 |
| Video | videos | is_short | boolean | not null, default false |
| Video | videos | uploader_id | Channel | @ManyToOne LAZY, FK, not null, index |
| UnauthenticatedSubscription | unauthenticated_subscriptions | id | String | @Id, unique, length=24, not null, index |
| UnauthenticatedSubscription | unauthenticated_subscriptions | subscribed_at | long | not null, index |

Schema creation: `hibernate.hbm2ddl.auto=validate` (`reference/Piped-Backend/src/main/resources/hibernate.cfg.xml:7`) — schema comes from Liquibase: `changelog/db.changelog-master.xml` → `version/0-init.xml` (per-dialect SQL incl. `0-1-init-pg.sql`), `1-fix-subs.xml`, `2-fix-playlist-reordering-in-postgresql.xml`.

## twitch_accounts (twitch-send-1, migration 20261129000001)
| Column | Type | Notes |
| --- | --- | --- |
| user_id | uuid PK | REFERENCES users(id) ON DELETE CASCADE |
| twitch_user_id / login / display_name | text | from OAuth validate |
| scopes | text | space-joined, default '' |
| access_token_blob | bytea | AES-256-GCM envelope (token_crypto) |
| refresh_token_blob | bytea NULL | AES-256-GCM envelope |
| expires_at / updated_at | timestamptz | access-token expiry; row touch time |

One linked Twitch account per Renard user. The blobs are never plaintext;
reading them needs the instance token key (`token_key` or the `hash_secret`
fallback). db API: `upsert_twitch_account`, `twitch_account`,
`twitch_credential`, `update_twitch_tokens`, `delete_twitch_account`
(`crates/db/src/twitch_accounts.rs`).

### youtube_accounts (yt-auth-2, owner-approved schema 2026-12-06)

| column | type | notes |
|---|---|---|
| user_id | uuid PK | → users(id) ON DELETE CASCADE |
| cookie_blob | bytea | AES-256-GCM envelope bound to user_id (GCM associated data) |
| updated_at | timestamptz | when the cookie was stored |
| last_test_at | timestamptz NULL | latest "Test my cookies" |
| last_test_result | text NULL | CHECK working / bot_check / expired / invalid |

One YouTube cookie jar per user. Sealed with the YouTube sub-key of the
same instance secret as Twitch (`rustpiped:youtube-cookies:v1` from
`token_key`, `rustpiped:youtube-cookies-from-hash-secret:v1` from the
`hash_secret` fallback); a blob copied to another row does not open.
Storing clears the last test. db API: `upsert_youtube_cookie`,
`youtube_account`, `youtube_cookie`, `record_youtube_cookie_test`,
`delete_youtube_account` (`crates/db/src/youtube_accounts.rs`).

### twitch_sessions (twitch-adfree-1, 2026-12-07; mirrors youtube_accounts)

| column | type | notes |
|---|---|---|
| user_id | uuid PK | → users(id) ON DELETE CASCADE |
| token_blob | bytea | AES-256-GCM envelope of the Twitch `auth-token`, bound to user_id |
| login | text | the Twitch account the token belonged to when stored |
| updated_at | timestamptz | when the token was stored |

One Twitch session token per user (ad-free viewing). Sealed with its own
sub-key (`rustpiped:twitch-session:v1` from `token_key`,
`rustpiped:twitch-session-from-hash-secret:v1` from `hash_secret`). db API:
`upsert_twitch_session`, `twitch_session`, `twitch_session_token`,
`delete_twitch_session` (`crates/db/src/twitch_sessions.rs`).

### sessions, device columns (api-app-2, 2026-12-25)

| column | type | notes |
|---|---|---|
| device_name | text NULL | named by an app at sign-in; null for web UI and Piped sessions |
| renew_secs | bigint NULL | sliding expiry: `session_user` moves `expires_at` this far ahead on each use; null keeps it fixed |

db API: `create_device_session`, `list_sessions`, `delete_user_session`
(`crates/db/src/sessions.rs`). The per-user cap removes the least recently
used sessions.

Since decisions-d `session_user` writes at most once a minute per session:
only when `last_used_at` is over a minute old, or a device session's
`expires_at` is more than a minute short of `now() + renew_secs`. So
`last_used_at` (and the least-recently-used order of the cap) has minute
resolution; a test that expects a use to reorder sessions must backdate
`last_used_at` first.

### Account limits (decisions-d)

- Playlists: at most `db::MAX_USER_PLAYLISTS` (200) per user, checked
  inside the `INSERT ... SELECT ... WHERE count < 200` of
  `create_playlist` and `create_playlist_v1`; the 201st is
  `DbError::LimitReached`, which the API answers as a 400 "You have
  reached the limit of 200 playlists." (Piped body shape; `/v1/` plain
  text). Creations racing at the limit may each pass.
- Usernames: new accounts (`/register`, `/v1/account/register`, the
  `create-user` CLI) are trimmed, then limited to ASCII letters, digits
  and `_-.` (`auth::validate_username`, then lowercased). Login never
  applies the rule, so older accounts with other characters still sign in.

## Index cleanup (decisions-c, migration 20261230000001)

- `subscription_group_channels_subscription_idx` on
  `(user_id, service, channel_id)`: serves the `ON DELETE CASCADE` from
  `subscriptions` (unsubscribe, import with replace, user delete), which
  scanned the whole table before.
- Dropped `subscriptions_user_service_idx` and
  `playlist_videos_playlist_id_idx`: the primary keys
  `(user_id, service, channel_id)` and `(playlist_id, position)` start
  with the same columns.

## feed_tokens (decisions-e, migration 20261230000002)

| column | type | notes |
|---|---|---|
| user_id | uuid PK | → users(id) ON DELETE CASCADE |
| token_hash | bytea UNIQUE | sha256 of the token (`rft_` + 64 hex); the token itself is never stored |
| created_at | timestamptz | when the current token was made |

One read-only feed token per user: it opens `GET /feed/rss` and nothing
else (it is never looked up as a session or API key). A new token
replaces the old one in the same row. db API: `set_feed_token`,
`feed_token_created`, `feed_token_user`, `delete_feed_token`
(`crates/db/src/feed_tokens.rs`).
