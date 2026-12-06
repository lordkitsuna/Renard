-- Per-user YouTube login cookie (yt-auth-2, schema owner-approved 2026-12-06).
-- One row per rustpiped user; the row disappears with the user.
-- cookie_blob is an AES-256-GCM envelope (see token_crypto) bound to the
-- owning user id: never plaintext, never readable without the instance
-- key, and a blob copied into another user's row does not decrypt.
-- last_test_* record the latest "Test my cookies" outcome (NULL = untested
-- since the cookie was last replaced).
CREATE TABLE youtube_accounts (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    cookie_blob bytea NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    last_test_at timestamptz,
    last_test_result text CHECK (last_test_result IN ('working', 'bot_check', 'expired', 'invalid'))
);
