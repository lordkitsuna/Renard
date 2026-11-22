-- Discovery time for feed items: when the refresher first stored the item.
-- Set once on INSERT (the feed upsert leaves it untouched on conflict).
ALTER TABLE feed_items ADD COLUMN discovered_at timestamptz NOT NULL DEFAULT now();

-- Backfill from the only stored timestamp for existing rows.
UPDATE feed_items SET discovered_at = fetched_at;

-- Cursor ordering for /x/feed: (discovered_at, service, video_id) ascending.
CREATE INDEX feed_items_discovered_at_idx ON feed_items (discovered_at, service, video_id);
