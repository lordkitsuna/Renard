CREATE TABLE playlist_prefs (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    service text NOT NULL DEFAULT 'youtube',
    playlist_id text NOT NULL,
    remember_positions boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, service, playlist_id)
);

CREATE INDEX playlist_prefs_user_id_idx ON playlist_prefs (user_id);
