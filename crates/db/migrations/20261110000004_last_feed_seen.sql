ALTER TABLE users ADD COLUMN IF NOT EXISTS last_feed_seen_at timestamptz;
