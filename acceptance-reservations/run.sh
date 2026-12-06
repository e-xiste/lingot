#!/usr/bin/env bash
# Lance une suite d'acceptation contre BASE_URL (défaut http://localhost:8080).
#   TEST_TOKEN=<jeton> ./run.sh functional|security|all|volume|slow
# Sortie standard : le rapport JSON par fonctionnalité (aussi écrit dans report.json).
# Le journal de Playwright va sur la sortie d'erreur. Code de sortie non nul au moindre échec.
set -u
cd "$(dirname "$0")"

suite="${1:-}"
case "$suite" in
  functional) dirs=(functional) ;;
  security)   dirs=(security) ;;
  all)        dirs=(functional security) ;;
  volume)     dirs=(volume); export VOLUME=1 ;;
  slow)       dirs=(slow); export SLOW=1 ;;
  *) echo "Usage : $0 functional|security|all|volume|slow" >&2; exit 2 ;;
esac

export BASE_URL="${BASE_URL:-http://localhost:8080}"
if [ -z "${TEST_TOKEN:-}" ]; then
  echo "Variable TEST_TOKEN absente : donner la valeur avec laquelle l'application a démarré" >&2
  exit 2
fi
# Les dépendances sont celles de la suite Todo : on les réutilise si elles sont déjà installées.
if [ ! -e node_modules ] && [ -d ../acceptance/node_modules/@playwright/test ]; then
  ln -s ../acceptance/node_modules node_modules
fi
if [ ! -d node_modules/@playwright/test ]; then
  echo "Dépendances absentes : lancer « npm ci && npx playwright install chromium » dans $(pwd)" >&2
  exit 2
fi
data="${DATA_DIR:-data/petit}"
[ "$suite" = volume ] && data="${DATA_DIR:-data/grand}"
if [ ! -f "$data/users.csv" ]; then
  echo "Jeu de données absent ($data) : le générer par tools/gen-data, puis l'importer dans l'application (voir README.md)" >&2
  exit 2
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
