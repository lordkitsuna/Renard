-- decisions-c (12-30, owner decision 35): indexes for the foreign key and
-- two that only repeated a primary key.
--
-- Deleting a subscription (unsubscribe, an import that replaces, deleting
-- a user) cascades to subscription_group_channels by
-- (user_id, service, channel_id); without an index each cascade scanned
-- the whole table.
CREATE INDEX IF NOT EXISTS subscription_group_channels_subscription_idx
    ON subscription_group_channels (user_id, service, channel_id);

-- The primary keys (user_id, service, channel_id) and (playlist_id,
-- position) already serve every lookup by their leading columns; these
-- two only cost writes.
DROP INDEX IF EXISTS subscriptions_user_service_idx;
DROP INDEX IF EXISTS playlist_videos_playlist_id_idx;
