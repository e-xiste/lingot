#!/bin/sh
# Réservations (Lingot) : import des jeux de l'annexe D et démarrage.
#   ./run.sh import <dossier>   vide les données puis charge les CSV
#   ./run.sh start              sert sur le port 8080, tâche planifiée comprise
set -eu
cd "$(dirname "$0")"
LINGOT="${LINGOT:-../../essais/bin/lingot-2ccf7e4}"

case "${1:-}" in
  import)
    src="${2:?Usage : ./run.sh import <dossier>}"
    rm -rf data
    mkdir -p data/import
    # users.csv (id,name,email,password,role) devient deux fichiers : les comptes
    # intégrés (auth_user) et les profils. Le nom, seul champ qui peut porter des
    # virgules ou des guillemets, est recopié tel quel entre le premier champ et les trois derniers.
    printf 'id,email,password\n' > data/import/auth_user.csv
    sed -E '1d; s/^([0-9]+),(.*),([^,]*),([^,]*),([^,]*)$/\1,\3,\4/' "$src/users.csv" >> data/import/auth_user.csv
    printf 'id,user_id,name,role\n' > data/import/profiles.csv
    sed -E '1d; s/^([0-9]+),(.*),([^,]*),([^,]*),([^,]*)$/\1,\1,\2,\5/' "$src/users.csv" >> data/import/profiles.csv
    cp "$src/services.csv" "$src/codes.csv" "$src/bookings.csv" data/import/
    "$LINGOT" import app --dir data/import
    rm -rf data/import
    ;;
  start)
    exec "$LINGOT" serve app
    ;;
  *)
    echo "Usage : $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
