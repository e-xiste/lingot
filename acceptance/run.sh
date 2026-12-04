#!/usr/bin/env bash
# Lance une suite d'acceptation contre BASE_URL (défaut http://localhost:8080).
#   ./run.sh functional|security|all|volume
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
  *) echo "Usage : $0 functional|security|all|volume" >&2; exit 2 ;;
esac

export BASE_URL="${BASE_URL:-http://localhost:8080}"
if [ ! -d node_modules/@playwright/test ]; then
  echo "Dépendances absentes : lancer « npm ci && npx playwright install chromium » dans $(pwd)" >&2
  exit 2
fi

mkdir -p test-results
export PW_JSON="test-results/playwright-$suite.json"
rm -f "$PW_JSON"
report="report.json"
[ "$suite" = volume ] && report="report-volume.json"

npx playwright test "${dirs[@]/%//}" >&2
pw_exit=$?

node tools/report.mjs "$suite" "$PW_JSON" "$report" "$pw_exit"
