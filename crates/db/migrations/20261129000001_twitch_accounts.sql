-- Per-user linked Twitch account (device-code sign-in, twitch-send-1).
-- One linked account per rustpiped user; the row disappears with the user.
-- The token columns hold AES-256-GCM envelopes (see token_crypto): never
-- plaintext, and never readable without the instance token key.
CREATE TABLE twitch_accounts (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    twitch_user_id text NOT NULL,
    login text NOT NULL,
    display_name text NOT NULL,
    scopes text NOT NULL DEFAULT '',
    access_token_blob bytea NOT NULL,
    refresh_token_blob bytea,
    expires_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
