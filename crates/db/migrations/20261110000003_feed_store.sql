CREATE TABLE channel_feed_state (
    service text NOT NULL DEFAULT 'youtube',
    channel_id text NOT NULL,
    next_refresh_at timestamptz NOT NULL DEFAULT now(),
    last_refresh_at timestamptz,
    last_new_video_at timestamptz,
    interval_secs bigint NOT NULL DEFAULT 1800,
    PRIMARY KEY (service, channel_id)
);

CREATE INDEX channel_feed_state_due_idx ON channel_feed_state (next_refresh_at);

CREATE TABLE feed_items (
    service text NOT NULL DEFAULT 'youtube',
    channel_id text NOT NULL,
    video_id text NOT NULL,
    uploaded_ms bigint NOT NULL DEFAULT 0,
    payload jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (service, channel_id, video_id)
);

CREATE INDEX feed_items_channel_idx ON feed_items (service, channel_id, uploaded_ms DESC);

CREATE INDEX feed_items_fetched_at_idx ON feed_items (fetched_at);
