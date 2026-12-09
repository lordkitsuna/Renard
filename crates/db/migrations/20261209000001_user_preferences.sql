-- Per-user web UI preferences (prefs-1): one JSON object per user, owned by
-- the api crate's `UiPrefs` (validated on write, read leniently: unknown or
-- invalid keys fall back to defaults). The row disappears with the user.
CREATE TABLE user_preferences (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    prefs jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
