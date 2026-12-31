#!/usr/bin/env bash
# ./run.sh import <dossier>   vide la base et charge les CSV de l'annexe C
# ./run.sh start              sert l'application au premier plan (PORT, défaut 8080)
# ./run.sh manage <…>        commande Django (check, migrate, makemigrations…)
# ./run.sh stop-db            arrête la base ; les données restent
# ./run.sh destroy            supprime la base, ses données et l'environnement Python
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
DATA="$HERE/.data"
VENV="$HERE/.venv"
PYTHON_VERSION=3.14.11
PG_IMAGE=postgres:18-alpine
# Une base par copie de la livraison : deux dossiers ne se marchent pas dessus.
ID=$(printf %s "$HERE" | sha256sum | cut -c1-8)
PG_NAME="jumeau-todo-django-$ID"
# Chemin court : celui d'une socket Unix est limité à 107 octets.
SOCKET_DIR="$HOME/.cache/jumeau-todo-django/$ID"

die() { echo "run.sh : $*" >&2; exit 1; }

secrets() {
  mkdir -p "$DATA"
  if [ ! -s "$DATA/env" ]; then
    (umask 077
     printf 'SECRET_KEY=%s\nDB_PASSWORD=%s\n' \
       "$(head -c 48 /dev/urandom | base64 | tr -d '\n+/=')" \
       "$(head -c 32 /dev/urandom | base64 | tr -d '\n+/=')" > "$DATA/env.tmp"
     mv "$DATA/env.tmp" "$DATA/env")
  fi
  set -a; . "$DATA/env"; set +a
  export DB_HOST="$SOCKET_DIR" STATIC_ROOT="$DATA/static" DJANGO_SETTINGS_MODULE=config.settings
  export PYTHONPATH="$HERE/app"
}

python_env() {
  local wanted
  wanted="$PYTHON_VERSION $(sha256sum < "$HERE/requirements.txt")"
  [ "$(cat "$VENV/.ready" 2>/dev/null)" = "$wanted" ] && return
  echo "Préparation de l'environnement Python…" >&2
  if command -v uv >/dev/null; then
    export UV_PYTHON_INSTALL_DIR="$DATA/python"
    uv venv -q --clear --managed-python --python "$PYTHON_VERSION" "$VENV"
    uv pip install -q --python "$VENV/bin/python" --compile-bytecode --require-hashes -r "$HERE/requirements.txt"
  else
    python3 -c 'import sys; sys.exit(sys.version_info < (3, 12))' || die "il faut uv, ou python3 >= 3.12 avec venv"
    python3 -m venv --clear "$VENV"
    "$VENV/bin/pip" install -q --require-hashes -r "$HERE/requirements.txt"
  fi
  echo "$wanted" > "$VENV/.ready"
}

database() {
  mkdir -p "$SOCKET_DIR"  # l'image en donne la propriété à son utilisateur postgres
  case "$(docker inspect -f '{{.State.Running}}' "$PG_NAME" 2>/dev/null || true)" in
    true) ;;
    false) docker start "$PG_NAME" >/dev/null ;;
    *)
      echo "Création de la base PostgreSQL…" >&2
      # Aucun réseau : la base n'est joignable que par la socket Unix.
      docker run -d --name "$PG_NAME" --network none --shm-size 1g --restart unless-stopped \
        -e POSTGRES_PASSWORD="$DB_PASSWORD" -e APP_PASSWORD="$DB_PASSWORD" \
        -e POSTGRES_INITDB_ARGS="--auth-local=scram-sha-256 --auth-host=scram-sha-256" \
        -e PGPASSWORD="$DB_PASSWORD" \
        -v "$PG_NAME:/var/lib/postgresql" \
        -v "$SOCKET_DIR:/var/run/postgresql" \
        -v "$HERE/db/init.sh:/docker-entrypoint-initdb.d/init.sh:ro" \
        "$PG_IMAGE" \
        -c shared_buffers=256MB -c effective_cache_size=2GB -c work_mem=8MB \
        -c random_page_cost=1.1 -c effective_io_concurrency=200 -c jit=off \
        -c wal_level=minimal -c max_wal_senders=0 -c max_wal_size=2GB -c wal_compression=lz4 \
        -c max_connections=60 >/dev/null ;;
  esac
  # Par TCP dans le conteneur : pendant l'initialisation, seule la socket répond.
  for _ in $(seq 600); do
    docker exec "$PG_NAME" pg_isready -q -h 127.0.0.1 -U postgres && return
    sleep 0.1
  done
  docker logs --tail 20 "$PG_NAME" >&2
  die "PostgreSQL ne répond pas"
}

# Migrations et fichiers statiques, seulement si le code ou le volume a changé.
schema() {
  local wanted
  wanted=$( { docker volume inspect -f '{{.CreatedAt}}' "$PG_NAME"
              cat "$HERE"/app/todo/migrations/*.py "$HERE"/app/todo/static/*; } | sha256sum)
  [ "$(cat "$DATA/schema" 2>/dev/null)" = "$wanted" ] && return
  "$VENV/bin/python" "$HERE/app/manage.py" migrate -v 0
  "$VENV/bin/python" "$HERE/app/manage.py" collectstatic -v 0 --noinput --clear
  echo "$wanted" > "$DATA/schema"
}

prepare() {
  command -v docker >/dev/null || die "Docker est requis"
  secrets; python_env; database; schema
}

case "${1:-}" in
  import)
    [ -d "${2:-}" ] || die "usage : ./run.sh import <dossier>"
    folder=$(cd "$2" && pwd -P)
    prepare
    exec "$VENV/bin/python" "$HERE/app/manage.py" import_csv "$folder"
    ;;
  start)
    prepare
    exec "$VENV/bin/granian" --interface wsgi config.wsgi:application \
      --host "${HOST:-127.0.0.1}" --port "${PORT:-8080}" --http 1 --no-ws \
      --workers "${WEB_WORKERS:-$(nproc)}" --blocking-threads "${WEB_THREADS:-2}" \
      --blocking-threads-idle-timeout 600 --respawn-failed-workers --workers-kill-timeout 10 \
      --static-path-mount "$STATIC_ROOT" --static-path-expires 31536000 --log-level warning
    ;;
  manage)  # commandes Django : ./run.sh manage check --deploy
    shift
    secrets; python_env; database
    exec "$VENV/bin/python" "$HERE/app/manage.py" "$@"
    ;;
  stop-db)
    docker stop "$PG_NAME" >/dev/null
    ;;
  destroy)
    docker stop "$PG_NAME" >/dev/null 2>&1 || true  # l'arrêt propre retire la socket
    docker rm "$PG_NAME" >/dev/null 2>&1 || true
    docker volume rm "$PG_NAME" >/dev/null 2>&1 || true
    rm -rf -- "${HERE:?}/.data" "${HERE:?}/.venv" "${SOCKET_DIR:?}"
    ;;
  *) die "usage : ./run.sh import <dossier> | start | manage … | stop-db | destroy" ;;
esac
