-- lib-4: what the live poll now learns about a live channel, for the
-- media-server live list and feed artwork.
ALTER TABLE twitch_live ADD COLUMN display_name text;
ALTER TABLE twitch_live ADD COLUMN avatar_url text;
ALTER TABLE twitch_live ADD COLUMN game text;
