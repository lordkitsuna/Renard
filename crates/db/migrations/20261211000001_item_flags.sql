-- What rustpiped has learned about a video's playability (lib-1): from
-- each upstream player answer, and later from channel-listing badges.
-- NULL = not known. Keyed by video, not channel: player answers don't know
-- the channel. Read by /x/feed as membersOnly / ageRestricted.
CREATE TABLE item_flags (
    service text NOT NULL,
    video_id text NOT NULL,
    members_only boolean,
    age_restricted boolean,
    checked_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (service, video_id)
);
