#!/usr/bin/env bash
# Notes (Symfony) : ./run.sh import <dossier> | ./run.sh start
# Requires Docker only. PostgreSQL 18 and the FrankenPHP application run in containers on the host network.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PORT="${PORT:-8080}"
DB_PORT="${NOTES_DB_PORT:-5440}"
WORKERS="${WORKERS:-16}"
DB_CTN=jumeau-notes-db
APP_CTN=jumeau-notes-app
IMAGE=jumeau-notes-app:latest
PG_VOLUME=jumeau-notes-pgdata
FILES_VOLUME=jumeau-notes-files
DATA="$HERE/data"

log() { printf '[run.sh %s] %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; }

secrets() {
  mkdir -p "$DATA"
  if [[ ! -f "$DATA/secret.env" ]]; then
    umask 077
    printf 'DB_PASSWORD=%s\nAPP_SECRET=%s\n' "$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')" \
      "$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')" > "$DATA/secret.env"
  fi
  # shellcheck disable=SC1091
  source "$DATA/secret.env"
}

build() { # rebuilds the image only when a source file changed
  local sum
  sum="$(cd "$HERE" && find app/src app/config app/templates app/public app/bin app/composer.lock app/.env docker sql -type f -print0 \
         | sort -z | xargs -0 sha1sum | sha1sum | cut -c1-40)"
  if [[ "$(docker image inspect -f '{{index .Config.Labels "notes.sources"}}' "$IMAGE" 2>/dev/null)" == "$sum" ]]; then return 0; fi
  log "building image $IMAGE"
  docker build -q --label "notes.sources=$sum" -t "$IMAGE" -f "$HERE/docker/Dockerfile" "$HERE" >/dev/null
}

psql_() { docker exec -i "$DB_CTN" psql -X -q -v ON_ERROR_STOP=1 -U notes -d notes -p "$DB_PORT" "$@"; }

db_up() {
  if [[ "$(docker inspect -f '{{.State.Running}}' "$DB_CTN" 2>/dev/null)" != "true" ]]; then
    docker rm -f "$DB_CTN" >/dev/null 2>&1 || true
    log "starting PostgreSQL on 127.0.0.1:$DB_PORT"
    docker run -d --name "$DB_CTN" --network host --shm-size=1g \
      -e POSTGRES_USER=notes -e POSTGRES_PASSWORD="$DB_PASSWORD" -e POSTGRES_DB=notes \
      -e POSTGRES_INITDB_ARGS="--encoding=UTF8 --locale-provider=builtin --builtin-locale=C.UTF-8" \
      -v "$PG_VOLUME":/var/lib/postgresql postgres:18-alpine \
      -c port="$DB_PORT" -c listen_addresses=127.0.0.1 -c max_connections=200 \
      -c shared_buffers=2GB -c effective_cache_size=8GB -c work_mem=16MB -c maintenance_work_mem=1GB \
      -c max_wal_size=8GB -c checkpoint_timeout=15min -c random_page_cost=1.1 -c effective_io_concurrency=200 \
      -c jit=off -c timezone=UTC -c shared_preload_libraries=pg_stat_statements -c max_parallel_maintenance_workers=4 >/dev/null
  fi
  for _ in $(seq 1 120); do
    if docker exec "$DB_CTN" pg_isready -q -h 127.0.0.1 -p "$DB_PORT" -U notes -d notes 2>/dev/null; then
      # The volume may come from an earlier checkout with another secret.env: align the password.
      printf "ALTER USER notes PASSWORD '%s';\n" "$DB_PASSWORD" | psql_ >/dev/null
      return 0
    fi
    sleep 0.5
  done
  log "PostgreSQL did not start"; docker logs --tail 30 "$DB_CTN" >&2; exit 1
}

clear_files() {
  docker run --rm -v "$FILES_VOLUME":/data/files --entrypoint find "$IMAGE" /data/files -mindepth 1 -delete
}

copy_csv() { # table(columns) file [options]
  log "COPY $1"
  psql_ -c "COPY $1 FROM STDIN (FORMAT csv, HEADER true${3:+, $3})" < "$2"
}

cmd_import() {
  local dir="${1:?usage: run.sh import <dossier>}"
  dir="$(cd "$dir" && pwd)"
  for f in users notebooks members notes note_keywords; do
    [[ -f "$dir/$f.csv" ]] || { log "missing $dir/$f.csv"; exit 1; }
  done
  secrets; build; db_up
  local t0=$SECONDS
  log "emptying the base, sessions, tokens and attached files"
  psql_ < "$HERE/sql/tables.sql"
  psql_ -c "CREATE TABLE import_keywords (note_id bigint, word text)"
  clear_files

  local work; work="$(mktemp -d "$DATA/import.XXXXXX")"
  log "hashing passwords (bcrypt cost 4, $(nproc) processes)"
  docker run --rm --network none --user "$(id -u):$(id -g)" -e APP_SECRET=import -e DATABASE_URL= \
    -v "$dir":/import:ro -v "$work":/work "$IMAGE" \
    php bin/console app:hash-users /import/users.csv /work/users.csv --jobs="$(nproc)" &
  local hash_pid=$!

  copy_csv "notebooks (id, name, created_at)" "$dir/notebooks.csv"
  copy_csv "members (notebook_id, user_id, role)" "$dir/members.csv"
  copy_csv "notes (id, notebook_id, author_id, title, body, pinned, remind_on, created_at, updated_at)" "$dir/notes.csv" "FORCE_NOT_NULL (body)"
  psql_ -c "ALTER TABLE notes ADD PRIMARY KEY (id)"
  log "search index (second session)"
  psql_ < "$HERE/sql/search_index.sql" &
  local index_pid=$!
  copy_csv "import_keywords (note_id, word)" "$dir/note_keywords.csv"
  wait "$hash_pid"
  copy_csv "users (id, email, password_hash, name)" "$work/users.csv"
  rm -f "$work/users.csv"; rmdir "$work"

  log "derived data (keywords, counters)"
  psql_ < "$HERE/sql/import.sql"
  log "keys and indexes"
  psql_ < "$HERE/sql/post_load.sql"
  wait "$index_pid"
  log "foreign keys, statistics"
  psql_ < "$HERE/sql/finish.sql"
  log "import done in $((SECONDS - t0)) s"
}

cmd_start() {
  secrets; build; db_up
  if [[ "$(psql_ -tAc "SELECT to_regclass('public.users') IS NOT NULL")" != "t" ]]; then
    log "empty base: creating the schema"
    psql_ < "$HERE/sql/tables.sql"
    psql_ -c "ALTER TABLE notes ADD PRIMARY KEY (id)"
    cat "$HERE/sql/post_load.sql" "$HERE/sql/search_index.sql" "$HERE/sql/finish.sql" | psql_
  fi
  docker rm -f "$APP_CTN" >/dev/null 2>&1 || true
  log "starting the application on port $PORT ($WORKERS workers)"
  exec docker run --rm --name "$APP_CTN" --network host \
    -e PORT="$PORT" -e WORKERS="$WORKERS" -e APP_SECRET="$APP_SECRET" -e FRANKENPHP_LOOP_MAX=50000 \
    -e DATABASE_URL="postgresql://notes:$DB_PASSWORD@127.0.0.1:$DB_PORT/notes?serverVersion=18&charset=utf8" \
    -v "$FILES_VOLUME":/data/files "$IMAGE"
}

cmd_stop() { # extra: stop and remove the containers (data volumes are kept)
  docker rm -f "$APP_CTN" "$DB_CTN" >/dev/null 2>&1 || true
}

case "${1:-}" in
  import) shift; cmd_import "$@" ;;
  start) cmd_start ;;
  stop) cmd_stop ;;
  *) echo "usage: $0 import <dossier> | start | stop" >&2; exit 2 ;;
esac
