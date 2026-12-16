#!/bin/sh
# Reprend les étapes `import` puis `start` du run.sh de la livraison, sans Docker dans Docker.
# La base est celle, partagée, du service `db` ; chaque démarrage recrée la base `fil` et
# repart du jeu de démonstration. Aucun service d'envoi en ligne : l'e-mail de bienvenue
# reste en file d'attente, l'inscription réussit (comportement prévu par le cahier).
set -eu
hex() { head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }
APP_SECRET=$(hex 32); PW=$(hex 24)
DATABASE_URL="postgresql://fil:$PW@$DB_HOST:5432/fil?serverVersion=18&charset=utf8"
export APP_SECRET DATABASE_URL
admin() { PGPASSWORD=app psql -X -q -v ON_ERROR_STOP=1 -h "$DB_HOST" -U app -d app "$@"; }
until pg_isready -q -h "$DB_HOST" -U app -d app; do sleep 0.5; done
admin -c "DROP DATABASE IF EXISTS fil WITH (FORCE)" -c "DROP ROLE IF EXISTS fil" \
      -c "CREATE ROLE fil LOGIN PASSWORD '$PW'" -c "CREATE DATABASE fil OWNER fil"

cd /app
mkdir -p var/sessions var/log
php bin/console cache:warmup -q
php bin/console app:import /seed -q
php bin/console messenger:setup-transports -q
exec fil-start
