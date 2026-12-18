#!/bin/sh
# Reprend les étapes `import` puis `start` du run.sh de la livraison, sans Docker dans Docker.
# La base est celle, partagée, du service `db` (fournisseur de locale builtin C.UTF-8, comme la
# livraison l'exige) ; chaque démarrage recrée la base `atlas` et repart du jeu de démonstration.
set -eu
hex() { head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }
PW=$(hex 24)
DATABASE_URL="pgsql://atlas:$PW@$DB_HOST:5432/atlas"
export DATABASE_URL
admin() { PGPASSWORD=app psql -X -q -v ON_ERROR_STOP=1 -h "$DB_HOST" -U app -d app "$@"; }
until pg_isready -q -h "$DB_HOST" -U app -d app; do sleep 0.5; done
admin -c "DROP DATABASE IF EXISTS atlas WITH (FORCE)" -c "DROP ROLE IF EXISTS atlas" \
      -c "CREATE ROLE atlas LOGIN PASSWORD '$PW'" -c "CREATE DATABASE atlas OWNER atlas"
sed -e "s/^SET work_mem = .*/SET work_mem = '32MB';/" -e "s/^SET maintenance_work_mem = .*/SET maintenance_work_mem = '64MB';/" /sql/schema.sql \
  | PGPASSWORD=$PW psql -X -q -v ON_ERROR_STOP=1 -h "$DB_HOST" -U atlas -d atlas
cd /app
exec frankenphp run --config /etc/frankenphp/Caddyfile
