SET client_min_messages = warning;
SET synchronous_commit = off;
SET maintenance_work_mem = '256MB';
UPDATE codes c SET uses = n FROM (SELECT code_id, count(*) AS n FROM bookings WHERE code_id IS NOT NULL GROUP BY code_id) u WHERE u.code_id = c.id;
DROP TABLE imp_users, imp_bookings;
SELECT setval(pg_get_serial_sequence('users', 'id'), coalesce(max(id), 0) + 1, false) FROM users;
SELECT setval(pg_get_serial_sequence('services', 'id'), coalesce(max(id), 0) + 1, false) FROM services;
SELECT setval(pg_get_serial_sequence('codes', 'id'), coalesce(max(id), 0) + 1, false) FROM codes;
SELECT setval(pg_get_serial_sequence('bookings', 'id'), coalesce(max(id), 0) + 1, false) FROM bookings;
\ir indexes.sql
VACUUM (ANALYZE);
