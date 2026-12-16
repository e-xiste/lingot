-- Keys and indexes, after the bulk load (see run.sh for the order of the sql files).
SET maintenance_work_mem = '1GB';
SET max_parallel_maintenance_workers = 4;

ALTER TABLE users ADD PRIMARY KEY (id);
CREATE UNIQUE INDEX users_email ON users (email);
ALTER TABLE notebooks ADD PRIMARY KEY (id);
ALTER TABLE attachments ADD PRIMARY KEY (id);
ALTER TABLE members ADD PRIMARY KEY (notebook_id, user_id);
ALTER TABLE note_versions ADD PRIMARY KEY (note_id, version);
ALTER TABLE note_keywords ADD PRIMARY KEY (note_id, word);
ALTER TABLE notebook_keywords ADD PRIMARY KEY (notebook_id, word);

CREATE INDEX members_user ON members (user_id, notebook_id);
CREATE INDEX notes_list ON notes (notebook_id, pinned DESC, updated_at DESC, id DESC);
CREATE INDEX notes_recent ON notes (notebook_id, updated_at DESC, id DESC);
CREATE INDEX notes_reminders ON notes (notebook_id, remind_on, id) WHERE remind_on IS NOT NULL;
CREATE INDEX note_keywords_list ON note_keywords (notebook_id, word, pinned DESC, updated_at DESC, note_id DESC);
CREATE INDEX attachments_note ON attachments (note_id, id);
CREATE INDEX sessions_user ON sessions (user_id);
CREATE INDEX api_tokens_user ON api_tokens (user_id);
