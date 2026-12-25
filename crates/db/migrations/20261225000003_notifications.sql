-- api-app-4: what the user wants to be told about a channel by an app:
-- new videos, and when it goes live. Kept with the subscription, so both
-- end together.
ALTER TABLE subscriptions ADD COLUMN notify_uploads boolean NOT NULL DEFAULT false;
ALTER TABLE subscriptions ADD COLUMN notify_live boolean NOT NULL DEFAULT false;
