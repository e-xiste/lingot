#!/bin/sh
# Reprend les étapes `import` puis `start` du run.sh de la livraison, sans `docker exec` :
# PostgreSQL est un conteneur voisin. Chaque démarrage repart du jeu de démonstration.
set -eu
cd /app
php() { frankenphp php-cli "$@"; }
sql() { psql -X -q -v ON_ERROR_STOP=1 -h db -U app -d app "$@"; }
export PGPASSWORD=app
until pg_isready -q -h db -U app -d app; do sleep 0.5; done

mkdir -p var/sessions/prod var/log
rm -f var/sessions/prod/sess_*
sql < sql/tables.sql
php bin/console app:import-users /seed/auth_user.csv
for t in lists members tasks tags task_tags; do
  cols=$(head -n1 "/seed/$t.csv" | tr -d '\r')
  sql -c "\\copy $t ($cols) FROM '/seed/$t.csv' WITH (FORMAT csv, HEADER true)"
done
sql < sql/constraints.sql
sql -c "VACUUM (ANALYZE)"

php bin/console cache:clear --no-warmup -q
php bin/console cache:warmup -q
exec frankenphp run --config /app/Caddyfile --adapter caddyfile
