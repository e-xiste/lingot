#!/usr/bin/env bash
# Lance une suite d'acceptation contre BASE_URL (défaut http://localhost:8080).
#   MAIL_KEY=<clé> ./run.sh functional|security|concurrence|all|slow|volume
# Sortie standard : le rapport JSON par fonctionnalité (aussi écrit dans report.json).
# Le journal de Playwright va sur la sortie d'erreur. Code de sortie non nul au moindre échec.
set -u
cd "$(dirname "$0")"

suite="${1:-}"
case "$suite" in
  functional)  dirs=(functional) ;;
  security)    dirs=(security) ;;
  concurrence) dirs=(concurrence) ;;
  all)         dirs=(functional security concurrence) ;;
  volume)      dirs=(volume); export VOLUME=1 ;;
  slow)        dirs=(slow); export SLOW=1 ;;
  *) echo "Usage : $0 functional|security|concurrence|all|slow|volume" >&2; exit 2 ;;
esac

export BASE_URL="${BASE_URL:-http://localhost:8080}"
if [ -z "${MAIL_KEY:-}" ]; then
  echo "Variable MAIL_KEY absente : donner la valeur avec laquelle l'application a démarré" >&2
  exit 2
fi
# Les dépendances sont celles de la suite Todo : on les réutilise si elles sont déjà installées.
if [ ! -e node_modules ] && [ -d ../acceptance/node_modules/@playwright/test ]; then
  ln -s ../acceptance/node_modules node_modules
fi
if [ ! -d node_modules/@playwright/test ]; then
  echo "Dépendances absentes : lancer « npm ci » dans $(pwd)" >&2
  exit 2
fi
data="${DATA_DIR:-data/petit}"
[ "$suite" = volume ] && data="${DATA_DIR:-data/grand}"
if [ ! -f "$data/users.csv" ]; then
  echo "Jeu de données absent ($data) : le générer par tools/gen-data, puis l'importer dans l'application (voir README.md)" >&2
  exit 2
fi
if [ "$suite" = slow ]; then
  if [ -n "${LIVRAISON:-}" ]; then
    if [ ! -x "$LIVRAISON/run.sh" ]; then
      echo "LIVRAISON=$LIVRAISON : pas de run.sh exécutable dans ce dossier" >&2
      exit 2
    fi
    echo "LIVRAISON donnée : la suite VIDE les données de l'application par « run.sh import », puis la démarre et l'arrête elle-même." >&2
  else
    echo "LIVRAISON absente : les tests de redémarrage et d'import (L2, L3) seront sautés." >&2
  fi
fi

mkdir -p test-results
export PW_JSON="test-results/playwright-$suite.json"
rm -f "$PW_JSON"
report="report.json"
[ "$suite" = volume ] && report="report-volume.json"
[ "$suite" = slow ] && report="report-slow.json"

npx playwright test "${dirs[@]/%//}" >&2
pw_exit=$?

node tools/report.mjs "$suite" "$PW_JSON" "$report" "$pw_exit"
