#!/usr/bin/env bash
# ./run.sh import <dossier> | ./run.sh start   (port : PORT, 8080 par défaut)
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
var="$root/var"
venv="$var/venv"
umask 077
mkdir -p "$var"

secret() { # crée au besoin un secret, puis l'affiche
  [ -s "$var/$1" ] || od -An -tx1 -N32 /dev/urandom | tr -d ' \n' >"$var/$1"
  cat "$var/$1"
}

prepare_python() {
  local stamp="$venv/requirements.txt" wanted="$root/app/requirements.txt"
  cmp -s "$stamp" "$wanted" && return
  if command -v uv >/dev/null; then
    uv venv -q --clear --python 3.14 "$venv"
    uv pip sync -q --compile-bytecode --python "$venv/bin/python" "$wanted"
  else
    python3 -m venv --clear "$venv"
    "$venv/bin/pip" install -q --require-hashes -r "$wanted"
  fi
  cp "$wanted" "$stamp"
}

# PostgreSQL : un conteneur à nous, sur le réseau de l'hôte (le relais de port de Docker double le temps
# d'une requête courte), qui n'écoute que sur 127.0.0.1, sauf si PGHOST désigne un serveur existant (PostgreSQL 18, voir LIVRAISON.md).
prepare_database() {
  export PGUSER="${PGUSER:-notes}" PGDATABASE="${PGDATABASE:-notes}"
  if [ -n "${PGHOST:-}" ]; then return; fi
  local name="${DB_CONTAINER:-jumeau-notes-django-db}"
  export PGHOST=127.0.0.1 PGPORT="${PGPORT:-5440}" PGPASSWORD
  PGPASSWORD="$(secret db_password)"
  case "$(docker inspect -f '{{.State.Running}}' "$name" 2>/dev/null || true)" in
    true) ;;
    false) docker start "$name" >/dev/null ;;
    *)
      docker run -d --name "$name" --network host -v "$name:/var/lib/postgresql" --shm-size=2g \
        -e POSTGRES_USER="$PGUSER" -e POSTGRES_DB="$PGDATABASE" -e POSTGRES_PASSWORD="$PGPASSWORD" \
        -e POSTGRES_INITDB_ARGS="--encoding=UTF8 --locale=C --locale-provider=builtin --builtin-locale=C.UTF-8" \
        postgres:18-alpine -c listen_addresses=127.0.0.1 -c port="$PGPORT" \
        -c shared_buffers=512MB -c effective_cache_size=4GB -c work_mem=16MB -c max_connections=60 \
        -c random_page_cost=1.1 -c effective_io_concurrency=200 -c jit=off \
        -c wal_level=minimal -c max_wal_senders=0 -c max_wal_size=4GB -c wal_compression=lz4 \
        -c max_parallel_maintenance_workers=3 >/dev/null
      ;;
  esac
  # Le port n'écoute en TCP qu'une fois l'initialisation finie.
  local tries=0
  until docker exec "$name" pg_isready -q -h 127.0.0.1 -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE"; do
    tries=$((tries + 1))
    [ "$tries" -lt 300 ] || { echo "PostgreSQL ne répond pas : docker logs $name" >&2; exit 1; }
    sleep 0.2
  done
}

case "${1:-}" in
  import)
    [ -d "${2:-}" ] || { echo "usage : $0 import <dossier>" >&2; exit 2; }
    folder="$(cd "$2" && pwd)"
    ;;
  start) ;;
  *) echo "usage : $0 import <dossier> | start" >&2; exit 2 ;;
esac

prepare_python
prepare_database
SECRET_KEY="$(secret secret_key)"
export SECRET_KEY
cd "$root/app"
if [ "$1" = import ]; then
  "$venv/bin/python" serve.py prepare
  exec "$venv/bin/python" manage.py import_csv "$folder"
fi
exec "$venv/bin/python" serve.py
