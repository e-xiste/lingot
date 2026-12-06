#!/usr/bin/env bash
# Todo application (Symfony 8.2 + Doctrine + PostgreSQL 18, served by FrankenPHP).
#   ./run.sh start            start the database (if needed) and the application on port 8080 (foreground)
#   ./run.sh import <folder>  empty the database, then load the CSV files of the folder
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$ROOT/app"
FRANKENPHP="$ROOT/bin/frankenphp"
PG_CONTAINER="${PG_CONTAINER:-poc-b-pg}"
PG_VOLUME="${PG_VOLUME:-poc-b-pgdata}"
PG_PORT="${PG_PORT:-5433}"
PG_IMAGE="${PG_IMAGE:-postgres:18}"
PORT="${PORT:-8080}"

php() { "$FRANKENPHP" php-cli "$@"; }
psql_app() { docker exec -i "$PG_CONTAINER" psql -X -q -v ON_ERROR_STOP=1 -p "$PG_PORT" -U app -d app "$@"; }
log() { printf '[run.sh %s] %s\n' "$(date +%T)" "$*" >&2; }

ensure_db() {
    local state
    state="$(docker inspect -f '{{.State.Running}}' "$PG_CONTAINER" 2>/dev/null)" || state=missing
    if [ "$state" = missing ]; then
        log "creating PostgreSQL container $PG_CONTAINER on 127.0.0.1:$PG_PORT"
        # Host network: no docker-proxy between the application and the database.
        docker run -d --name "$PG_CONTAINER" \
            --network host \
            -v "$PG_VOLUME:/var/lib/postgresql" \
            -e POSTGRES_USER=app -e POSTGRES_PASSWORD=app -e POSTGRES_DB=app \
            -e POSTGRES_INITDB_ARGS="--locale-provider=builtin --locale=C.UTF-8" \
            --shm-size=1g \
            "$PG_IMAGE" \
            -c listen_addresses=127.0.0.1 -c port="$PG_PORT" \
            -c shared_buffers=2GB -c effective_cache_size=8GB -c work_mem=16MB \
            -c maintenance_work_mem=1GB -c max_connections=200 -c random_page_cost=1.1 \
            -c max_wal_size=4GB -c checkpoint_timeout=15min \
            -c max_parallel_maintenance_workers=4 >/dev/null
    elif [ "$state" = false ]; then
        log "starting PostgreSQL container $PG_CONTAINER"
        docker start "$PG_CONTAINER" >/dev/null
    fi
    local i
    for i in $(seq 1 120); do
        # pg_isready over TCP: the init phase of the image listens on the socket only.
        if docker exec "$PG_CONTAINER" pg_isready -q -h 127.0.0.1 -p "$PG_PORT" -U app -d app 2>/dev/null; then
            return 0
        fi
        sleep 0.5
    done
    log "PostgreSQL did not become ready"; exit 1
}

ensure_schema() {
    if [ "$(docker exec "$PG_CONTAINER" psql -X -tA -p "$PG_PORT" -U app -d app -c "SELECT to_regclass('public.tasks') IS NOT NULL")" != t ]; then
        log "creating the schema"
        psql_app < "$APP/sql/tables.sql"
        psql_app < "$APP/sql/constraints.sql"
    fi
}

ensure_env() {
    cd "$APP"
    if [ ! -f .env.local ]; then
        printf 'APP_SECRET=%s\n' "$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')" > .env.local
    fi
    mkdir -p var/sessions/prod var/log
    # Compile the .env files (optional: without Composer, Symfony reads the .env files).
    if [ ! -f .env.local.php ] || [ .env.local -nt .env.local.php ] || [ .env -nt .env.local.php ]; then
        command -v composer >/dev/null && composer dump-env prod -q >/dev/null 2>&1 || true
    fi
}

ensure_app() {
    ensure_env
    APP_ENV=prod APP_DEBUG=0 php bin/console cache:clear --no-warmup -q
    APP_ENV=prod APP_DEBUG=0 php bin/console cache:warmup -q
}

cmd_start() {
    ensure_db
    ensure_schema
    ensure_app
    cd "$APP"
    log "listening on http://127.0.0.1:$PORT"
    # Keep Caddy's own state files inside the delivery folder.
    export XDG_CONFIG_HOME="$APP/var/caddy/config" XDG_DATA_HOME="$APP/var/caddy/data"
    export APP_ENV=prod APP_DEBUG=0 PORT
    exec "$FRANKENPHP" run --config "$APP/Caddyfile" --adapter caddyfile
}

copy_csv() { # table file
    local table="$1" file="$2" cols
    cols="$(head -n1 "$file" | tr -d '\r' | sed 's/^\xEF\xBB\xBF//')"
    if ! [[ "$cols" =~ ^[a-z_]+(,[a-z_]+)*$ ]]; then
        log "bad header in $file: $cols"; return 1
    fi
    docker exec -i "$PG_CONTAINER" psql -X -q -v ON_ERROR_STOP=1 -p "$PG_PORT" -U app -d app \
        -c "COPY $table ($cols) FROM STDIN WITH (FORMAT csv, HEADER true)" < "$file"
    log "$table loaded"
}

cmd_import() {
    local dir="${1:-}"
    if [ -z "$dir" ] || [ ! -d "$dir" ]; then
        echo "usage: $0 import <folder with the CSV files>" >&2; exit 2
    fi
    dir="$(cd "$dir" && pwd)"
    local f
    for f in auth_user lists members tasks tags task_tags; do
        [ -f "$dir/$f.csv" ] || { log "missing $dir/$f.csv"; exit 1; }
    done
    ensure_db
    log "emptying the database"
    psql_app < "$APP/sql/tables.sql" 2>/dev/null
    ensure_env

    log "loading CSV files"
    local pids=()
    (cd "$APP" && APP_ENV=prod APP_DEBUG=0 php bin/console app:import-users "$dir/auth_user.csv") & pids+=($!)
    copy_csv lists "$dir/lists.csv" & pids+=($!)
    copy_csv members "$dir/members.csv" & pids+=($!)
    copy_csv tasks "$dir/tasks.csv" & pids+=($!)
    copy_csv tags "$dir/tags.csv" & pids+=($!)
    copy_csv task_tags "$dir/task_tags.csv" & pids+=($!)
    local p failed=0
    for p in "${pids[@]}"; do wait "$p" || failed=1; done
    [ "$failed" = 0 ] || { log "import failed"; exit 1; }

    log "building indexes and foreign keys"
    psql_app < "$APP/sql/constraints.sql"
    log "analyzing"
    psql_app -c "VACUUM (ANALYZE)"
    # Sessions of the previous data set are no longer valid.
    rm -rf "$APP/var/sessions/prod"/sess_* 2>/dev/null || true
    log "import done"
}

case "${1:-}" in
    start) cmd_start ;;
    import) shift; cmd_import "$@" ;;
    *) echo "usage: $0 start | import <folder>" >&2; exit 2 ;;
esac
