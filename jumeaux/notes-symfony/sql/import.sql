-- Derived data after COPY of the CSV files (see run.sh). Runs before post_load.sql.
SET work_mem = '512MB';
INSERT INTO note_keywords (note_id, word, notebook_id, pinned, updated_at)
SELECT k.note_id, k.word, n.notebook_id, n.pinned, n.updated_at
FROM import_keywords k JOIN notes n ON n.id = k.note_id;
DROP TABLE import_keywords;

INSERT INTO notebook_keywords (notebook_id, word, count)
SELECT notebook_id, word, count(*) FROM note_keywords GROUP BY notebook_id, word ORDER BY notebook_id, word;

UPDATE notebooks b SET note_count = c.n
FROM (SELECT notebook_id, count(*) AS n FROM notes GROUP BY notebook_id) c
WHERE b.id = c.notebook_id;
