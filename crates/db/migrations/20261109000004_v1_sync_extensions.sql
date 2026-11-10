ALTER TABLE playlists ADD COLUMN thumbnail_url text;

ALTER TABLE playlist_videos
    ADD COLUMN uploader_channel_id text,
    ADD COLUMN uploader_avatar text,
    ADD COLUMN uploader_verified boolean NOT NULL DEFAULT false,
    ADD COLUMN upload_date bigint;

ALTER TABLE watch_history
    ADD COLUMN watched_state text NOT NULL DEFAULT 'watching'
        CHECK (watched_state IN ('planned', 'watching', 'completed', 'dropped')),
    ADD COLUMN position_millis bigint,
    ADD COLUMN uploader_channel_id text,
    ADD COLUMN uploader_avatar text,
    ADD COLUMN uploader_verified boolean NOT NULL DEFAULT false,
    ADD COLUMN upload_date bigint;

CREATE TABLE playlist_bookmarks (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    service text NOT NULL DEFAULT 'youtube',
    playlist_id text NOT NULL,
    title text NOT NULL,
    description text NOT NULL DEFAULT '',
    thumbnail_url text,
    video_count bigint,
    uploader_channel_id text,
    uploader_name text NOT NULL DEFAULT '',
    uploader_avatar text,
    uploader_verified boolean NOT NULL DEFAULT false,
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, service, playlist_id)
);

CREATE INDEX playlist_bookmarks_user_added_idx ON playlist_bookmarks (user_id, added_at DESC);
