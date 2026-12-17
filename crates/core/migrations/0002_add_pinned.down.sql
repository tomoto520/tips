DROP INDEX IF EXISTS idx_notes_pinned_updated;
ALTER TABLE notes DROP COLUMN pinned;
