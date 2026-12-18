#!/usr/bin/env bash
# Atlas (Symfony) : ./run.sh import <dossier> | start | build | stop
# Prérequis : Docker. PostgreSQL 18 et FrankenPHP tournent en conteneurs (réseau de l'hôte).
set -euo pipefail
cd "$(dirname "$0")"
HERE="$(pwd)"
PG=jumeau-atlas-pg
APP=jumeau-atlas-app
IMAGE=jumeau-atlas-app
PGPORT="${ATLAS_PGPORT:-5440}"

pg_up() {
  if [ -z "$(docker ps -q -f name="^${PG}$")" ]; then
    if [ -n "$(docker ps -aq -f name="^${PG}$")" ]; then
      docker start "$PG" >/dev/null
    else
      docker run -d --name "$PG" --network host --shm-size=512m \
        -e POSTGRES_USER=atlas -e POSTGRES_PASSWORD=atlas -e POSTGRES_DB=atlas \
        -e POSTGRES_INITDB_ARGS="--locale-provider=builtin --builtin-locale=C.UTF-8 --encoding=UTF8" \
        -v jumeau-atlas-pgdata:/var/lib/postgresql -v jumeau-atlas-pgsock:/var/run/postgresql \
        postgres:18-alpine postgres -c listen_addresses=127.0.0.1 -c port="$PGPORT" \
        -c shared_buffers=1GB -c effective_cache_size=4GB -c work_mem=32MB -c max_connections=200 \
        -c jit=off -c random_page_cost=1.1 -c max_wal_size=4GB -c checkpoint_timeout=15min \
        -c wal_level=minimal -c max_wal_senders=0 >/dev/null
    fi
  fi
  for _ in $(seq 1 60); do
    if docker exec "$PG" pg_isready -U atlas -p "$PGPORT" -h /var/run/postgresql >/dev/null 2>&1 \
       && docker exec "$PG" psql -U atlas -p "$PGPORT" -h /var/run/postgresql -d atlas -c 'select 1' >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.5
  done
  echo "PostgreSQL ne répond pas" >&2; exit 1
}

build() {
  (cd app && composer install --no-dev --no-interaction --quiet)
  docker build -q -t "$IMAGE" -f docker/Dockerfile . >/dev/null
}

case "${1:-}" in
  import)
    dir="${2:?usage: ./run.sh import <dossier>}"
    dir="$(cd "$dir" && pwd)"
    pg_up
    docker exec "$PG" rm -rf /tmp/atlas-import
    docker exec "$PG" mkdir -p /tmp/atlas-import
    docker cp "$dir/countries.csv" "$PG:/tmp/atlas-import/countries.csv" >/dev/null
    docker cp "$dir/cities.csv" "$PG:/tmp/atlas-import/cities.csv" >/dev/null
    docker exec -i "$PG" psql -q -U atlas -p "$PGPORT" -h /var/run/postgresql -d atlas -f - < "$HERE/sql/schema.sql"
    docker exec "$PG" rm -rf /tmp/atlas-import
    # Version des données, lue par l'application à chaque requête (volume du socket partagé).
    docker exec "$PG" sh -c "psql -U atlas -p $PGPORT -h /var/run/postgresql -d atlas -tAc \"SELECT v FROM meta WHERE k = 'version'\" > /var/run/postgresql/atlas-version.tmp && chmod 644 /var/run/postgresql/atlas-version.tmp && mv /var/run/postgresql/atlas-version.tmp /var/run/postgresql/atlas-version"
    if [ -z "$(docker images -q "$IMAGE")" ]; then build; fi
    echo "import terminé"
    ;;
  start)
    pg_up
    if [ -z "$(docker images -q "$IMAGE")" ]; then build; fi
    docker rm -f "$APP" >/dev/null 2>&1 || true
    exec docker run --rm --name "$APP" --network host -e PORT="${PORT:-8080}" \
      -e ATLAS_VERSION_FILE=/var/run/postgresql/atlas-version \
      -e DATABASE_URL="pgsql://atlas:atlas@localhost:${PGPORT}/atlas?host=/var/run/postgresql" \
      -v jumeau-atlas-pgsock:/var/run/postgresql "$IMAGE"
    ;;
  build)
    build
    ;;
  stop)
    docker rm -f "$APP" "$PG" >/dev/null 2>&1 || true
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | start | build | stop" >&2; exit 2
    ;;
esac
