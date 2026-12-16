-- Last step: foreign keys (they lock notes, so they wait for search_index.sql), sequences, statistics.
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
