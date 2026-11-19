-- Dead-channel bookkeeping: how many consecutive refreshes found the channel
-- gone (extractor NotFound or channel RSS 404) and when the streak started.
ALTER TABLE channel_feed_state
    ADD COLUMN gone_count int NOT NULL DEFAULT 0,
    ADD COLUMN gone_since timestamptz NULL;
