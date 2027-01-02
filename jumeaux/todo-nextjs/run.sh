#!/usr/bin/env bash
# ./run.sh import <dossier>   vide la base, puis charge les CSV de l'annexe C
# ./run.sh start              sert l'application sur PORT (8080 par défaut), au premier plan
set -euo pipefail

usage() { echo "Usage : $0 import <dossier> | start" >&2; exit 2; }
case "${1:-}" in
  import) [ -d "${2:-}" ] || usage; folder=$(cd "$2" && pwd) ;;
  start) ;;
  *) usage ;;
esac

root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
app=$root/app
secret=$root/.data/db-password
name=jumeau-todo-nextjs-db
image=postgres:18-alpine
export DB_PORT=${DB_PORT:-5440}
export NEXT_TELEMETRY_DISABLED=1 NODE_ENV=production

psql() { docker exec -i "$name" psql -qXAt -h /var/run/postgresql -p "$DB_PORT" -U todo -d todo "$@"; }

database() {
  local state
  state=$(docker inspect -f '{{.State.Running}}' "$name" 2>/dev/null) || state=absent
  if [ "$state" = absent ]; then
    # Réseau de l'hôte, écoute locale seule : le relais de ports de Docker
    # ajouterait sa latence à chaque requête.
    docker run -d --name "$name" --network host --shm-size 256m \
      -v jumeau-todo-nextjs-data:/var/lib/postgresql \
      -e POSTGRES_USER=todo -e POSTGRES_DB=todo -e POSTGRES_PASSWORD="$(openssl rand -hex 24)" \
      -e POSTGRES_INITDB_ARGS="--locale-provider=builtin --builtin-locale=C.UTF-8 --encoding=UTF8 --auth-host=scram-sha-256" \
      -e PGPORT="$DB_PORT" "$image" \
      -c port="$DB_PORT" -c listen_addresses=127.0.0.1 -c max_connections=50 \
      -c shared_buffers=384MB -c effective_cache_size=2GB -c work_mem=8MB -c maintenance_work_mem=256MB \
      -c random_page_cost=1.1 -c jit=off -c max_wal_size=2GB \
      -c wal_level=minimal -c max_wal_senders=0 >/dev/null
  elif [ "$state" != true ]; then
    docker start "$name" >/dev/null
  fi
  # Par TCP : pendant sa première initialisation, l'image n'écoute que la socket.
  for _ in $(seq 300); do
    docker exec "$name" pg_isready -q -h 127.0.0.1 -p "$DB_PORT" -U todo && break
    sleep 0.2
  done
  if [ ! -s "$secret" ]; then
    mkdir -p "$root/.data"
    (umask 077; openssl rand -hex 24 > "$secret")
    echo "alter role todo password '$(<"$secret")'" | psql
  fi
  DATABASE_URL="postgres://todo:$(<"$secret")@127.0.0.1:$DB_PORT/todo"
  export DATABASE_URL
}

dependencies() {
  if [ ! -f node_modules/.package-lock.json ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
    npm ci --include=dev --no-fund --no-audit
  fi
}

build() {
  if [ -f .next/standalone/.ready ] &&
    [ -z "$(find src public next.config.ts tsconfig.json package-lock.json -newer .next/standalone/.ready -print -quit)" ]; then
    return
  fi
  npx next build
  cp -r public .next/standalone/
  cp -r .next/static .next/standalone/.next/
  touch .next/standalone/.ready
}

command -v docker >/dev/null || { echo "Docker est requis." >&2; exit 1; }
command -v node >/dev/null || { echo "Node.js 22.18 ou plus récent est requis." >&2; exit 1; }

cd "$app"
dependencies
if [ "$1" = import ]; then
  database
  # Hachages et lectures de fichiers partagent ce groupe de fils.
  UV_THREADPOOL_SIZE=8 exec node scripts/database.ts import "$folder"
fi
build
database
node scripts/database.ts init
export PORT=${PORT:-8080} HOSTNAME=${BIND:-0.0.0.0}
exec node server/cluster.ts
