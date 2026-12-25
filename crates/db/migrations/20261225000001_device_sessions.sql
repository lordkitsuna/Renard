-- Named device sessions (api-app-2): a session an app started for a named
-- device. `renew_secs` makes its expiry slide: each use moves `expires_at`
-- that far into the future. Both are null for every other session (web UI,
-- Piped clients), whose expiry stays fixed.
ALTER TABLE sessions ADD COLUMN device_name text;
ALTER TABLE sessions ADD COLUMN renew_secs bigint;
