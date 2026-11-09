CREATE TABLE subscription_groups (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX subscription_groups_user_idx ON subscription_groups (user_id, created_at);

CREATE TABLE subscription_group_channels (
    group_id uuid NOT NULL REFERENCES subscription_groups (id) ON DELETE CASCADE,
    user_id uuid NOT NULL,
    service text NOT NULL DEFAULT 'youtube',
    channel_id text NOT NULL,
    PRIMARY KEY (group_id, channel_id),
    FOREIGN KEY (user_id, service, channel_id)
        REFERENCES subscriptions (user_id, service, channel_id) ON DELETE CASCADE
);
