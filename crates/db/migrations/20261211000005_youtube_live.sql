-- lib-6: YouTube streams live right now, per channel, from the channel's
-- Live tab. started_ms is when rustpiped first saw the stream live.
CREATE TABLE youtube_live (
    channel_id text NOT NULL,
    video_id text NOT NULL,
    title text,
    viewers bigint,
    thumbnail_url text,
    started_ms bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_id, video_id)
);
CREATE INDEX youtube_live_video_idx ON youtube_live (video_id);
