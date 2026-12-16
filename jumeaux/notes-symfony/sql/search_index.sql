-- The trigram index of the search (3.7). Its build is the longest step of the import (about 40 s for
-- 1 000 000 notes), so run.sh runs it in a second session while the other steps go on.
SET maintenance_work_mem = '1GB';
SET max_parallel_maintenance_workers = 4;
CREATE INDEX notes_search ON notes USING gin (lower(title || E'\n' || body) gin_trgm_ops);
