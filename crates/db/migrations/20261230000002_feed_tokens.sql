-- decisions-e (12-30, owner item 1): a read-only feed token per user.
--
-- RSS readers keep the feed URL in plain sight (and sync it, log it,
-- share it); with the session token in that URL anyone holding the link
-- could act as the user. A feed token only opens GET /feed/rss. One per
-- user; a new one replaces the old. Only its sha256 is stored.
CREATE TABLE feed_tokens (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    token_hash bytea NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);
