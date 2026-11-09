CREATE TABLE playlists (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    service text NOT NULL DEFAULT 'youtube',
    name text NOT NULL,
    description text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX playlists_user_id_idx ON playlists (user_id);

CREATE TABLE playlist_videos (
    playlist_id uuid NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    position bigint NOT NULL,
    video_id text NOT NULL,
    title text,
    uploader_name text,
    uploader_url text,
    thumbnail_url text,
    duration bigint,
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (playlist_id, position)
);

CREATE INDEX playlist_videos_playlist_id_idx ON playlist_videos (playlist_id);
