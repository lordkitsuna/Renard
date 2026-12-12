-- Per-channel display data shared by all subscribers (lib-3): name,
-- handle, avatar, banner and description, refreshed in the background
-- (YouTube: on channel fetches plus a weekly catch-up; Twitch: daily).
-- /x/subscriptions prefers it over the values stored at subscribe time.
CREATE TABLE channel_meta (
    service text NOT NULL,
    channel_id text NOT NULL,
    name text,
    handle text,
    avatar_url text,
    banner_url text,
    description text,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (service, channel_id)
);
