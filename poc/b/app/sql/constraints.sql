-- Secondary indexes, unique constraints and foreign keys.
CREATE UNIQUE INDEX users_email_uniq ON users (lower(email));
CREATE UNIQUE INDEX members_list_user_uniq ON members (list_id, user_id);
CREATE INDEX members_user_idx ON members (user_id, list_id) INCLUDE (role);
-- List page (all tasks) in display order: due ASC NULLS LAST, id.
CREATE INDEX tasks_list_due_idx ON tasks (list_id, due, id);
-- List page filtered on done, dashboard counters (index-only), today page.
CREATE INDEX tasks_list_done_due_idx ON tasks (list_id, done, due, id);
CREATE UNIQUE INDEX tags_list_name_uniq ON tags (list_id, name);
CREATE UNIQUE INDEX task_tags_task_tag_uniq ON task_tags (task_id, tag_id);
CREATE INDEX task_tags_tag_idx ON task_tags (tag_id, task_id);
CREATE UNIQUE INDEX api_tokens_hash_uniq ON api_tokens (token_hash);
CREATE INDEX api_tokens_user_idx ON api_tokens (user_id);

ALTER TABLE members   ADD CONSTRAINT members_list_fk   FOREIGN KEY (list_id) REFERENCES lists (id) ON DELETE CASCADE;
ALTER TABLE members   ADD CONSTRAINT members_user_fk   FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
ALTER TABLE tasks     ADD CONSTRAINT tasks_list_fk     FOREIGN KEY (list_id) REFERENCES lists (id) ON DELETE CASCADE;
ALTER TABLE tags      ADD CONSTRAINT tags_list_fk      FOREIGN KEY (list_id) REFERENCES lists (id) ON DELETE CASCADE;
ALTER TABLE task_tags ADD CONSTRAINT task_tags_task_fk FOREIGN KEY (task_id) REFERENCES tasks (id) ON DELETE CASCADE;
ALTER TABLE task_tags ADD CONSTRAINT task_tags_tag_fk  FOREIGN KEY (tag_id)  REFERENCES tags (id)  ON DELETE CASCADE;
ALTER TABLE api_tokens ADD CONSTRAINT api_tokens_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;

-- Dashboard counters.
INSERT INTO list_stats (list_id, done, due, n)
SELECT list_id, done, due, count(*) FROM tasks GROUP BY list_id, done, due;
CREATE UNIQUE INDEX list_stats_key ON list_stats (list_id, done, due) NULLS NOT DISTINCT;

CREATE FUNCTION list_stats_ins() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO list_stats AS s (list_id, done, due, n)
    SELECT list_id, done, due, count(*) FROM new_rows GROUP BY list_id, done, due ORDER BY list_id, done, due
    ON CONFLICT (list_id, done, due) DO UPDATE SET n = s.n + EXCLUDED.n;
    RETURN NULL;
END $$;

CREATE FUNCTION list_stats_del() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE list_stats s SET n = s.n - d.c
      FROM (SELECT list_id, done, due, count(*) AS c FROM old_rows GROUP BY list_id, done, due) d
     WHERE s.list_id = d.list_id AND s.done = d.done AND s.due IS NOT DISTINCT FROM d.due;
    RETURN NULL;
END $$;

CREATE FUNCTION list_stats_upd() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    WITH delta AS (
        SELECT list_id, done, due, sum(c) AS c FROM (
            SELECT list_id, done, due, 1 AS c FROM new_rows
            UNION ALL
            SELECT list_id, done, due, -1 FROM old_rows
        ) x GROUP BY list_id, done, due HAVING sum(c) <> 0
    )
    INSERT INTO list_stats AS s (list_id, done, due, n)
    SELECT list_id, done, due, c FROM delta ORDER BY list_id, done, due
    ON CONFLICT (list_id, done, due) DO UPDATE SET n = s.n + EXCLUDED.n;
    RETURN NULL;
END $$;

CREATE FUNCTION list_stats_drop() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM list_stats s USING old_rows o WHERE s.list_id = o.id;
    RETURN NULL;
END $$;

CREATE TRIGGER tasks_stats_ins AFTER INSERT ON tasks REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION list_stats_ins();
CREATE TRIGGER tasks_stats_del AFTER DELETE ON tasks REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT EXECUTE FUNCTION list_stats_del();
CREATE TRIGGER tasks_stats_upd AFTER UPDATE ON tasks REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION list_stats_upd();
CREATE TRIGGER lists_stats_drop AFTER DELETE ON lists REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT EXECUTE FUNCTION list_stats_drop();

-- Identifiers created by the application must not collide with imported ones.
DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['users', 'lists', 'members', 'tasks', 'tags', 'task_tags', 'api_tokens'] LOOP
        EXECUTE format('SELECT setval(pg_get_serial_sequence(%L, ''id''), (SELECT coalesce(max(id), 0) + 1 FROM %I), false)', t, t);
    END LOOP;
END $$;
