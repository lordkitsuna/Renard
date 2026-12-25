-- The newest-first feed of the app (api-app-2) pages by upload time.
CREATE INDEX feed_items_uploaded_idx ON feed_items (uploaded_ms DESC, service, video_id);
