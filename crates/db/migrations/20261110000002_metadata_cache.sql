CREATE TABLE metadata_cache (
    service text NOT NULL DEFAULT 'youtube',
    kind text NOT NULL,
    cache_key text NOT NULL,
    payload jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (service, kind, cache_key)
);

CREATE INDEX metadata_cache_fetched_at_idx ON metadata_cache (fetched_at);
