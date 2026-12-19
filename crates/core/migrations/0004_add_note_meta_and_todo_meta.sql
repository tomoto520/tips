ALTER TABLE notes ADD COLUMN tag TEXT NOT NULL DEFAULT '';
ALTER TABLE notes ADD COLUMN variant TEXT NOT NULL DEFAULT 'default';

ALTER TABLE todos ADD COLUMN due_at TEXT;
ALTER TABLE todos ADD COLUMN priority TEXT NOT NULL DEFAULT 'normal';
ALTER TABLE todos ADD COLUMN source_note_id INTEGER REFERENCES notes(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_todos_due ON todos (completed ASC, due_at);
CREATE INDEX IF NOT EXISTS idx_todos_source ON todos (source_note_id);
