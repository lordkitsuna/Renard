-- Per-user Twitch session token for ad-free viewing (twitch-adfree-1,
-- DECISIONS "optional ad-free viewing via a separately pasted Twitch
-- session token, stored encrypted per user"). One row per rustpiped user;
-- the row disappears with the user. token_blob is an AES-256-GCM envelope
-- (see token_crypto) bound to the owning user id; login is the Twitch
-- account the token belonged to when it was stored (shown to its owner).
CREATE TABLE twitch_sessions (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    token_blob bytea NOT NULL,
    login text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
