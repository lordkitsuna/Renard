-- Twitch follows store the login/handle; NULL for YouTube subscriptions.
ALTER TABLE subscriptions ADD COLUMN handle text NULL;
