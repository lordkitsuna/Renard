CREATE TABLE subscriptions (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    service text NOT NULL DEFAULT 'youtube',
    channel_id text NOT NULL,
    name text,
    avatar_url text,
    verified boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, service, channel_id)
);

CREATE INDEX subscriptions_user_service_idx ON subscriptions (user_id, service);
