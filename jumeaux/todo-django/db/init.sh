#!/bin/sh
# Exécuté une seule fois par l'image PostgreSQL : l'application n'est pas superutilisateur.
set -e
psql -v ON_ERROR_STOP=1 -v pw="$APP_PASSWORD" -U postgres <<'SQL'
CREATE ROLE todo LOGIN PASSWORD :'pw';
CREATE DATABASE todo OWNER todo;
SQL
