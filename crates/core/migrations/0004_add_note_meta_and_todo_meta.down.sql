DROP INDEX IF EXISTS idx_todos_source;
DROP INDEX IF EXISTS idx_todos_due;

ALTER TABLE todos DROP COLUMN source_note_id;
ALTER TABLE todos DROP COLUMN priority;
ALTER TABLE todos DROP COLUMN due_at;

ALTER TABLE notes DROP COLUMN variant;
ALTER TABLE notes DROP COLUMN tag;
