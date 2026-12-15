#!/usr/bin/env bash
# Application Réservations (Symfony + FrankenPHP + PostgreSQL).
#   ./run.sh import <dossier>   vide les données puis charge les CSV
#   ./run.sh start              démarre l'application au premier plan (PORT, défaut 8080)
#   ./run.sh stop               arrête et supprime le conteneur PostgreSQL
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$HERE/app"
VAR="$HERE/var"
FRANKEN="$HERE/bin/frankenphp"
FRANKEN_VERSION="1.14.1"
PG="${PG_CONTAINER:-jumeau-resa-pg}"
PG_VOLUME="$PG-data"
PG_IMAGE="postgres:18-alpine"
export DB_PORT="${DB_PORT:-5440}"
HASH_JOBS=4

install() {
    mkdir -p "$VAR" "$HERE/bin"
    if [ ! -x "$FRANKEN" ]; then
        echo "Téléchargement de FrankenPHP $FRANKEN_VERSION..." >&2
        curl -fsSL -o "$FRANKEN.tmp" "https://github.com/php/frankenphp/releases/download/v$FRANKEN_VERSION/frankenphp-linux-$(uname -m)-gnu"
        chmod +x "$FRANKEN.tmp" && mv "$FRANKEN.tmp" "$FRANKEN"
    fi
    if [ ! -f "$APP/vendor/autoload_runtime.php" ]; then
        (cd "$APP" && composer install --no-dev --no-scripts --no-interaction --classmap-authoritative --quiet)
        rm -rf "$APP/var/cache/prod"
    fi
    [ -s "$VAR/secret" ] || (umask 077 && head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$VAR/secret")
    if [ ! -s "$VAR/db_password" ]; then
        # Nouveau mot de passe : une base créée avec l'ancien ne s'ouvrirait plus.
        docker rm -f "$PG" >/dev/null 2>&1 || true
        docker volume rm -f "$PG_VOLUME" >/dev/null 2>&1 || true
        (umask 077 && head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$VAR/db_password")
    fi
    export APP_ENV=prod APP_DEBUG=0 APP_DIR="$APP" CLOCK_FILE="$VAR/clock" XDG_CONFIG_HOME="$VAR/caddy" XDG_DATA_HOME="$VAR/caddy"
    export FRANKENPHP_LOOP_MAX=0                       # les workers ne se recyclent pas
    export WORKERS="${WORKERS:-$(( $(nproc) * 2 ))}"   # les requêtes attendent surtout la base : deux workers par cœur
    APP_SECRET="$(cat "$VAR/secret")"; export APP_SECRET
    DB_PASSWORD="$(cat "$VAR/db_password")"; export DB_PASSWORD
    if [ ! -d "$APP/var/cache/prod" ]; then
        (cd "$APP" && "$FRANKEN" php-cli bin/console cache:warmup --quiet)
    fi
}

psql_do() {
    docker exec -i -e PGPASSWORD="$DB_PASSWORD" "$PG" psql -h 127.0.0.1 -p "$DB_PORT" -U resa -d resa -q -X -v ON_ERROR_STOP=1 "$@"
}

db_up() {
    if [ "$(docker inspect -f '{{.State.Running}}' "$PG" 2>/dev/null || true)" != "true" ]; then
        docker rm -f "$PG" >/dev/null 2>&1 || true
        # Réseau de l'hôte, écoute sur la seule boucle locale : pas de mandataire Docker entre l'application et la base.
        docker run -d --name "$PG" --network host --shm-size=256m \
            -e POSTGRES_USER=resa -e POSTGRES_DB=resa -e POSTGRES_PASSWORD="$DB_PASSWORD" \
            -e POSTGRES_INITDB_ARGS="--auth-local=scram-sha-256 --auth-host=scram-sha-256" \
            -v "$PG_VOLUME:/var/lib/postgresql" \
            "$PG_IMAGE" -c listen_addresses=127.0.0.1 -c port="$DB_PORT" -c shared_buffers=256MB -c max_connections=64 \
            -c effective_cache_size=2GB -c random_page_cost=1.1 -c jit=off >/dev/null
    fi
    # Le serveur définitif écoute aussi en TCP dans le conteneur ; celui de l'initialisation, non.
    for _ in $(seq 1 600); do
        docker exec "$PG" pg_isready -q -h 127.0.0.1 -p "$DB_PORT" -U resa -d resa 2>/dev/null && return 0
        sleep 0.1
    done
    echo "PostgreSQL ne démarre pas" >&2
    exit 1
}

# Envoie un fichier CSV dans un COPY lu sur l'entrée de psql.
copy_csv() {
    echo "COPY $1 FROM STDIN WITH (FORMAT csv, HEADER);"
    # Tolère un BOM, des fins de ligne CRLF et l'absence de saut de ligne final.
    sed -e '1s/^\xEF\xBB\xBF//' -e 's/\r$//' -e '$a\' "$2"
    echo '\.'
}

cmd_import() {
    local dir="${1:?usage: ./run.sh import <dossier>}"
    for f in users services codes bookings; do
        [ -f "$dir/$f.csv" ] || { echo "Fichier manquant : $dir/$f.csv" >&2; exit 1; }
    done
    local t0; t0=$(date +%s.%N)
    step() { printf '  %-28s %6.2f s\n' "$1" "$(echo "$(date +%s.%N) - $t0" | bc)" >&2; }
    install
    db_up
    docker exec "$PG" mkdir -p /tmp/sql
    docker cp -q "$HERE/sql/." "$PG:/tmp/sql/"
    step "base prête"
    {
        echo '\ir /tmp/sql/import_pre.sql'
        copy_csv imp_users "$dir/users.csv"
        copy_csv "services (id, name, duration_min, price_cents, active)" "$dir/services.csv"
        copy_csv "codes (id, code, percent, valid_until, max_uses, active)" "$dir/codes.csv"
        copy_csv imp_bookings "$dir/bookings.csv"
    } | psql_do
    step "CSV chargés"
    # Hachage des mots de passe (bcrypt par pgcrypto) réparti sur plusieurs sessions, pendant la reprise des réservations.
    local pids=()
    for k in $(seq 0 $((HASH_JOBS - 1))); do
        psql_do -c "INSERT INTO users (id, name, email, password_hash, role)
            SELECT id, name, email, crypt(password, gen_salt('bf', 4)), role FROM imp_users WHERE id % $HASH_JOBS = $k" &
        pids+=($!)
    done
    psql_do -c "SET synchronous_commit = off; INSERT INTO bookings (id, client_id, staff_id, service_id, start_at, end_at, duration_min, price_cents, code_id,
            discount_percent, discount_cents, total_cents, status, cancel_reason, created_at, reminded_at)
        SELECT id, client_id, staff_id, service_id, extract(epoch FROM start)::bigint, extract(epoch FROM start)::bigint + duration_min * 60,
            duration_min, price_cents, code_id, discount_percent, discount_cents, total_cents, status, cancel_reason,
            extract(epoch FROM created_at)::bigint, extract(epoch FROM reminded_at)::bigint
        FROM imp_bookings" &
    pids+=($!)
    for p in "${pids[@]}"; do wait "$p"; done
    step "mots de passe hachés"
    echo '\ir /tmp/sql/import_post.sql' | psql_do >/dev/null
    step "index et statistiques"
    echo "Import terminé."
}

cmd_start() {
    install
    # Chemin court : la base tourne déjà et porte le schéma jusqu'à sa dernière contrainte (démarrage après import).
    if ! psql_do -c "SELECT 1 / count(*) FROM pg_constraint WHERE conname = 'bookings_code_fk'" >/dev/null 2>&1; then
        db_up
        docker exec "$PG" mkdir -p /tmp/sql
        docker cp -q "$HERE/sql/." "$PG:/tmp/sql/"
        printf '%s\n' 'SET client_min_messages = warning;' '\ir /tmp/sql/schema.sql' '\ir /tmp/sql/indexes.sql' | psql_do
    fi
    rm -f "$VAR/clock"   # au démarrage, l'horloge est réelle
    cd "$APP"
    # Tâche planifiée : une exécution toutes les 60 secondes, suspendue quand l'horloge est fixée.
    (
        trap 'kill "$s" 2>/dev/null; exit 0' TERM INT
        while :; do
            sleep 60 & s=$!
            wait "$s"
            "$FRANKEN" php-cli bin/console app:jobs:run --auto >/dev/null 2>&1 || true
        done
    ) &
    local sched=$!
    "$FRANKEN" run --config "$HERE/Caddyfile" --adapter caddyfile &
    local srv=$!
    trap 'kill "$srv" "$sched" 2>/dev/null || true' INT TERM
    trap 'kill "$srv" "$sched" 2>/dev/null || true; wait 2>/dev/null || true' EXIT
    wait "$srv" || true
}

cmd_stop() {
    docker rm -f "$PG" >/dev/null 2>&1 || true
    docker volume rm -f "$PG_VOLUME" >/dev/null 2>&1 || true
    rm -f "$VAR/db_password"
}

case "${1:-}" in
    import) shift; cmd_import "$@" ;;
    start) cmd_start ;;
    stop) cmd_stop ;;
    install) install ;;
    *) echo "usage: ./run.sh import <dossier> | start | stop" >&2; exit 2 ;;
esac
