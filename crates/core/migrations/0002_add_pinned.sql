ALTER TABLE notes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;

CREATE INDEX idx_notes_pinned_updated ON notes (pinned DESC, updated_at DESC);
