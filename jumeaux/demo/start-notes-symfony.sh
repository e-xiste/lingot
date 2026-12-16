#!/bin/sh
# Reprend les étapes `import` puis `start` du run.sh de la livraison, sans Docker dans Docker.
# La base est celle, partagée, du service `db` ; chaque démarrage recrée la base `notes` et
# repart du jeu de démonstration. pg_stat_statements (relevés de l'essai) est retiré : il exige
# un superutilisateur et ne sert pas à l'application.
set -eu
hex() { head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }
APP_SECRET=$(hex 32); PW=$(hex 24)
DATABASE_URL="postgresql://notes:$PW@$DB_HOST:5432/notes?serverVersion=18&charset=utf8"
export APP_SECRET DATABASE_URL
admin() { PGPASSWORD=app psql -X -q -v ON_ERROR_STOP=1 -h "$DB_HOST" -U app -d app "$@"; }
db() { PGPASSWORD=$PW psql -X -q -v ON_ERROR_STOP=1 -h "$DB_HOST" -U notes -d notes "$@"; }
copy() { db -c "\\copy $1 FROM '$2' (FORMAT csv, HEADER true${3:+, $3})"; }
until pg_isready -q -h "$DB_HOST" -U app -d app; do sleep 0.5; done
admin -c "DROP DATABASE IF EXISTS notes WITH (FORCE)" -c "DROP ROLE IF EXISTS notes" \
      -c "CREATE ROLE notes LOGIN PASSWORD '$PW'" -c "CREATE DATABASE notes OWNER notes"

sed '/pg_stat_statements/d' /sql/tables.sql | db
db -c "CREATE TABLE import_keywords (note_id bigint, word text)"
mkdir -p /tmp/import
php /app/bin/console app:hash-users /seed/users.csv /tmp/import/users.csv --jobs=1 -q
copy "notebooks (id, name, created_at)" /seed/notebooks.csv
copy "members (notebook_id, user_id, role)" /seed/members.csv
copy "notes (id, notebook_id, author_id, title, body, pinned, remind_on, created_at, updated_at)" /seed/notes.csv "FORCE_NOT_NULL (body)"
db -c "ALTER TABLE notes ADD PRIMARY KEY (id)"
copy "import_keywords (note_id, word)" /seed/note_keywords.csv
copy "users (id, email, password_hash, name)" /tmp/import/users.csv
rm -rf /tmp/import
cat /sql/import.sql /sql/post_load.sql /sql/search_index.sql /sql/finish.sql | db

cd /app
mkdir -p var/sessions var/log
php bin/console cache:warmup -q
exec frankenphp run --config /etc/frankenphp/Caddyfile
