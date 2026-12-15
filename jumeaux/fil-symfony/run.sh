#!/usr/bin/env bash
# Fil (Symfony 8.2, FrankenPHP worker mode, PostgreSQL 18), see LIVRAISON.md.
#   ./run.sh import <folder>   empty all data, then load the CSV files of annex C
#   ./run.sh start             serve in the foreground on $PORT (default 8080)
#   ./run.sh build             rebuild the application image
#   ./run.sh stop-db           stop the database container
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IMAGE="jumeau-fil-symfony:latest"
APP_CONTAINER="${APP_CONTAINER:-jumeau-fil-app}"
PG_CONTAINER="${PG_CONTAINER:-jumeau-fil-pg}"
PG_VOLUME="${PG_CONTAINER}-data"
PG_SOCKET_VOLUME="${PG_CONTAINER}-socket"
SESSION_VOLUME="${APP_CONTAINER}-sessions"
PG_PORT="${PG_PORT:-5440}"
DATA="$HERE/.data"

secrets() {
	mkdir -p "$DATA"
	chmod 700 "$DATA"
	[ -s "$DATA/app_secret" ] || head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' >"$DATA/app_secret"
	[ -s "$DATA/pg_password" ] || head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n' >"$DATA/pg_password"
	APP_SECRET="$(cat "$DATA/app_secret")"
	PG_PASSWORD="$(cat "$DATA/pg_password")"
	# Unix socket, shared by a volume: cheaper than TCP for every query.
	DATABASE_URL="postgresql://fil:${PG_PASSWORD}@localhost:${PG_PORT}/fil?serverVersion=18&charset=utf8&host=/var/run/postgresql"
}

build() {
	docker build -q -t "$IMAGE" -f "$HERE/docker/Dockerfile" "$HERE" >/dev/null
}

ensure_image() {
	docker image inspect "$IMAGE" >/dev/null 2>&1 || build
}

ensure_db() {
	if [ "$(docker inspect -f '{{.State.Running}}' "$PG_CONTAINER" 2>/dev/null)" != "true" ]; then
		docker rm -f "$PG_CONTAINER" >/dev/null 2>&1 || true
		# Host network: no docker-proxy between the application and the base.
		docker run -d --name "$PG_CONTAINER" --network host \
			-e POSTGRES_USER=fil -e POSTGRES_DB=fil -e POSTGRES_PASSWORD="$PG_PASSWORD" \
			-v "$PG_VOLUME:/var/lib/postgresql" -v "$PG_SOCKET_VOLUME:/var/run/postgresql" --shm-size=1g \
			postgres:18-alpine \
			-c listen_addresses=127.0.0.1 -c port="$PG_PORT" \
			-c shared_buffers=1GB -c effective_cache_size=6GB -c work_mem=16MB \
			-c maintenance_work_mem=1GB -c max_connections=200 \
			-c wal_level=minimal -c max_wal_senders=0 -c max_wal_size=8GB \
			-c random_page_cost=1.1 -c jit=off \
			-c max_parallel_maintenance_workers=2 >/dev/null
	fi
	for _ in $(seq 1 120); do
		if docker exec "$PG_CONTAINER" pg_isready -q -U fil -d fil -h 127.0.0.1 -p "$PG_PORT" 2>/dev/null; then
			return 0
		fi
		sleep 0.5
	done
	echo "PostgreSQL did not start" >&2
	exit 1
}

run_in_app() {
	docker run --rm --network host \
		-e APP_SECRET="$APP_SECRET" -e DATABASE_URL="$DATABASE_URL" \
		-v "$SESSION_VOLUME:/app/var/sessions" -v "$PG_SOCKET_VOLUME:/var/run/postgresql" "$@"
}

cmd="${1:-}"
case "$cmd" in
import)
	[ -n "${2:-}" ] && [ -d "$2" ] || { echo "usage: $0 import <folder>" >&2; exit 2; }
	dir="$(cd "$2" && pwd)"
	secrets
	build
	ensure_db
	run_in_app -v "$dir:/import:ro" "$IMAGE" sh -c \
		'php bin/console app:import /import && php bin/console messenger:setup-transports --quiet'
	;;
start)
	secrets
	ensure_image
	ensure_db
	docker rm -f "$APP_CONTAINER" >/dev/null 2>&1 || true
	exec docker run --rm --init --name "$APP_CONTAINER" --network host \
		-e APP_SECRET="$APP_SECRET" -e DATABASE_URL="$DATABASE_URL" \
		-e PORT="${PORT:-8080}" -e WORKERS="${WORKERS:-8}" \
		-e MAIL_URL="${MAIL_URL:-http://127.0.0.1:8099/mail}" -e MAIL_KEY="${MAIL_KEY:-}" \
		-v "$SESSION_VOLUME:/app/var/sessions" -v "$PG_SOCKET_VOLUME:/var/run/postgresql" \
		"$IMAGE" fil-start
	;;
build)
	build
	;;
stop-db)
	docker rm -f "$PG_CONTAINER" >/dev/null
	;;
*)
	echo "usage: $0 import <folder> | start | build | stop-db" >&2
	exit 2
	;;
esac
