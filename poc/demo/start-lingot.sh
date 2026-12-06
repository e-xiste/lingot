#!/bin/sh
# Chaque démarrage repart du jeu de démonstration : c'est la remise à zéro.
set -eu
cd /srv
rm -f data/todo.redb
lingot import app --dir /seed
exec lingot serve app
