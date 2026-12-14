#!/bin/sh
# Chaque démarrage repart du jeu de démonstration : c'est la remise à zéro.
# APP choisit l'application (reservations, fil, notes, ui, site, todo).
set -eu
cd "/apps/${APP:?APP non définie}"
rm -rf data/* 2>/dev/null || true
# Secrets jetés à chaque démarrage : le jeton opérateur et la clé du service d'e-mail ne servent à personne.
TEST_TOKEN=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
LINGOT_SECRET_MAIL_KEY=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
export TEST_TOKEN LINGOT_SECRET_MAIL_KEY
# Le jeu importé à la construction de l'image se recopie tel quel.
if [ -d "/prebuilt/$APP" ]; then
  cp -a "/prebuilt/$APP/." data/
fi
exec lingot serve app
