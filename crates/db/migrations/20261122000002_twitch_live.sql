-- Live state of Twitch channels, written by the live poller (step sources-2b2b).
-- One row per currently live channel: the row exists only while the stream is
-- live, so an offline channel leaves no trace here (its feed item stays).
-- viewers and started_ms mirror the Twitch API fields (viewers count, and the
-- stream start as Unix milliseconds); a change in started_ms is a new stream.
CREATE TABLE IF NOT EXISTS twitch_live (
    channel_id text PRIMARY KEY,
    login text NOT NULL,
    title text NOT NULL,
    viewers bigint NOT NULL,
    started_ms bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
