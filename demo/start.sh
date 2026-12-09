#!/bin/sh
# Chaque démarrage repart du jeu de démonstration : c'est la remise à zéro.
# APP choisit l'application (reservations, fil, notes, ui, site).
set -eu
cd "/apps/${APP:?APP non définie}"
rm -f data/*.redb
# Secrets jetés à chaque démarrage : le jeton opérateur et la clé du service d'e-mail ne servent à personne.
TEST_TOKEN=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
LINGOT_SECRET_MAIL_KEY=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
export TEST_TOKEN LINGOT_SECRET_MAIL_KEY
if [ -d "/seed/$APP" ]; then
  lingot migrate app
  lingot import app --dir "/seed/$APP"
fi
exec lingot serve app
