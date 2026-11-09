CREATE TABLE watch_history (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    service text NOT NULL DEFAULT 'youtube',
    video_id text NOT NULL,
    title text,
    uploader_name text,
    uploader_url text,
    thumbnail_url text,
    duration bigint,
    position_seconds bigint NOT NULL DEFAULT 0,
    watched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, service, video_id)
);

CREATE INDEX watch_history_user_id_watched_at_idx
    ON watch_history (user_id, watched_at DESC);
