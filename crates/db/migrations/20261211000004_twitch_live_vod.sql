-- lib-5: the VOD a live stream is being recorded into, so the broadcast's
-- feed item can turn into a playable VOD when the stream ends.
ALTER TABLE twitch_live ADD COLUMN archive_vod_id text;
