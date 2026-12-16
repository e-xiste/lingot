-- Run after the bulk load, or right after tables.sql on an empty base.
SET maintenance_work_mem = '1GB';
SET max_parallel_maintenance_workers = 4;

ALTER TABLE users ADD PRIMARY KEY (id);
CREATE UNIQUE INDEX users_email ON users (email);
ALTER TABLE notebooks ADD PRIMARY KEY (id);
ALTER TABLE notes ADD PRIMARY KEY (id);
ALTER TABLE attachments ADD PRIMARY KEY (id);
ALTER TABLE members ADD PRIMARY KEY (notebook_id, user_id);
ALTER TABLE note_versions ADD PRIMARY KEY (note_id, version);
ALTER TABLE note_keywords ADD PRIMARY KEY (note_id, word);
ALTER TABLE notebook_keywords ADD PRIMARY KEY (notebook_id, word);

CREATE INDEX members_user ON members (user_id, notebook_id);
CREATE INDEX notes_list ON notes (notebook_id, pinned DESC, updated_at DESC, id DESC);
CREATE INDEX notes_recent ON notes (notebook_id, updated_at DESC, id DESC);
CREATE INDEX notes_reminders ON notes (notebook_id, remind_on, id) WHERE remind_on IS NOT NULL;
CREATE INDEX notes_search ON notes USING gin (lower(title || E'\n' || body) gin_trgm_ops);
CREATE INDEX note_keywords_list ON note_keywords (notebook_id, word, pinned DESC, updated_at DESC, note_id DESC);
CREATE INDEX attachments_note ON attachments (note_id, id);
CREATE INDEX sessions_user ON sessions (user_id);
CREATE INDEX api_tokens_user ON api_tokens (user_id);

ALTER TABLE members ADD CONSTRAINT members_role CHECK (role IN ('owner', 'editor', 'reader'));
ALTER TABLE sessions ADD FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
ALTER TABLE api_tokens ADD FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
ALTER TABLE members ADD FOREIGN KEY (notebook_id) REFERENCES notebooks (id) ON DELETE CASCADE;
ALTER TABLE members ADD FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
ALTER TABLE notes ADD FOREIGN KEY (notebook_id) REFERENCES notebooks (id) ON DELETE CASCADE;
ALTER TABLE notes ADD FOREIGN KEY (author_id) REFERENCES users (id);
ALTER TABLE note_versions ADD FOREIGN KEY (note_id) REFERENCES notes (id) ON DELETE CASCADE;
ALTER TABLE note_keywords ADD FOREIGN KEY (note_id) REFERENCES notes (id) ON DELETE CASCADE;
ALTER TABLE notebook_keywords ADD FOREIGN KEY (notebook_id) REFERENCES notebooks (id) ON DELETE CASCADE;
ALTER TABLE attachments ADD FOREIGN KEY (note_id) REFERENCES notes (id) ON DELETE CASCADE;

DO $$ BEGIN
    PERFORM setval(pg_get_serial_sequence('users', 'id'), COALESCE((SELECT max(id) FROM users), 0) + 1, false);
    PERFORM setval(pg_get_serial_sequence('notebooks', 'id'), COALESCE((SELECT max(id) FROM notebooks), 0) + 1, false);
    PERFORM setval(pg_get_serial_sequence('notes', 'id'), COALESCE((SELECT max(id) FROM notes), 0) + 1, false);
END $$;

-- Wider sample of the indexed text: better LIKE estimates for the search planner.
ALTER INDEX notes_search ALTER COLUMN 1 SET STATISTICS 1000;
VACUUM (ANALYZE);
