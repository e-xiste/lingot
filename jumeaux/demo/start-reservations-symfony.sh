#!/bin/sh
# Reprend les étapes `import` puis `start` du run.sh de la livraison, sans `docker exec`.
# La livraison se connecte à 127.0.0.1 : ce conteneur partage l'espace réseau de PostgreSQL
# (`network_mode: service:db`), et son code n'est pas modifié. Chaque démarrage repart du jeu
# de démonstration. TEST_TOKEN n'est pas définie : les points /_test/ répondent 404.
set -eu
hex() { head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }
APP_SECRET=$(hex 32); DB_PASSWORD=$(hex 24)
export APP_SECRET DB_PASSWORD
admin() { PGPASSWORD=app psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$DB_PORT" -U app -d app "$@"; }
sql() { PGPASSWORD=$DB_PASSWORD psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$DB_PORT" -U resa -d resa "$@"; }
until pg_isready -q -h 127.0.0.1 -p "$DB_PORT" -U app -d app; do sleep 0.5; done

admin -c "DROP DATABASE IF EXISTS resa WITH (FORCE)" -c "DROP ROLE IF EXISTS resa" \
      -c "CREATE ROLE resa LOGIN PASSWORD '$DB_PASSWORD'" -c "CREATE DATABASE resa OWNER resa"
# `\copy` et non des données en ligne : le client de Debian (17) envoie `\.` au serveur 18, qui le lit comme une ligne.
# `printf` et non `echo` : celui de sh lit `\c` comme « arrêter d'écrire ».
copy() { printf '%s\n' "\\copy $1 FROM '/seed/$2.csv' WITH (FORMAT csv, HEADER)"; }
{
  echo '\ir /srv/sql/import_pre.sql'
  copy imp_users users
  copy "services (id, name, duration_min, price_cents, active)" services
  copy "codes (id, code, percent, valid_until, max_uses, active)" codes
  copy imp_bookings bookings
  cat <<'SQL'
INSERT INTO users (id, name, email, password_hash, role)
  SELECT id, name, email, crypt(password, gen_salt('bf', 4)), role FROM imp_users;
INSERT INTO bookings (id, client_id, staff_id, service_id, start_at, end_at, duration_min, price_cents, code_id,
    discount_percent, discount_cents, total_cents, status, cancel_reason, created_at, reminded_at)
  SELECT id, client_id, staff_id, service_id, extract(epoch FROM start)::bigint, extract(epoch FROM start)::bigint + duration_min * 60,
    duration_min, price_cents, code_id, discount_percent, discount_cents, total_cents, status, cancel_reason,
    extract(epoch FROM created_at)::bigint, extract(epoch FROM reminded_at)::bigint
  FROM imp_bookings;
\ir /srv/sql/import_post.sql
SQL
} | sql >/dev/null
[ "$(sql -At -c 'SELECT count(*) > 0 FROM bookings')" = t ] || { echo "jeu de démonstration non chargé" >&2; exit 1; }

cd /app
frankenphp php-cli bin/console cache:clear --no-warmup -q
frankenphp php-cli bin/console cache:warmup -q
# Tâche planifiée de la livraison : une exécution par minute.
( while sleep 60; do frankenphp php-cli bin/console app:jobs:run --auto >/dev/null 2>&1 || true; done ) &
exec frankenphp run --config /srv/Caddyfile --adapter caddyfile
