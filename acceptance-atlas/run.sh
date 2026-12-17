#!/usr/bin/env bash
# Lance la suite d'acceptation d'Atlas contre une application déjà importée et démarrée.
#   ./run.sh functional|components|a11y|weight|security|concurrence|all|volume [base_url]
# Sortie standard : le rapport JSON par exigence (aussi écrit dans report.json, report-<groupe>.json).
# Le journal de Playwright va sur la sortie d'erreur. Code de sortie non nul au moindre échec.
set -u
cd "$(dirname "$0")"

suite="${1:-}"
case "$suite" in
  functional|components|a11y|weight|security|concurrence) dirs=("$suite") ;;
  all)    dirs=(functional components a11y weight security concurrence) ;;
  volume) dirs=(volume); export VOLUME=1 ;;
  *) echo "Usage : $0 functional|components|a11y|weight|security|concurrence|all|volume [base_url]" >&2; exit 2 ;;
esac
[ -n "${2:-}" ] && BASE_URL="$2"
export BASE_URL="${BASE_URL:-http://localhost:8080}"

# Dépendances : node_modules/ complet (npm ci), sinon celles de la suite Todo liées, et axe seul dans axe_modules/.
if [ ! -e node_modules ] && [ -d ../acceptance/node_modules/@playwright/test ]; then
  ln -s ../acceptance/node_modules node_modules
fi
if [ ! -d node_modules/@playwright/test ]; then
  echo "Dépendances absentes : lancer « npm ci » dans $(pwd)" >&2
  exit 2
fi
if [ ! -d node_modules/@axe-core/playwright ] && [ ! -d axe_modules/node_modules/@axe-core/playwright ]; then
  axe_version=$(node -p 'require("./package.json").devDependencies["@axe-core/playwright"]')
  echo "axe absent de node_modules : installation de @axe-core/playwright@$axe_version dans axe_modules/" >&2
  mkdir -p axe_modules
  (cd axe_modules && [ -f package.json ] || echo '{"private":true}' > package.json)
  npm install --prefix axe_modules --no-audit --no-fund --no-save "@axe-core/playwright@$axe_version" >&2 || { echo "installation d'axe impossible" >&2; exit 2; }
fi

data="${DATA_DIR:-data/petit}"
[ "$suite" = volume ] && data="${DATA_DIR:-data/grand}"
if [ ! -f "$data/cities.csv" ] || [ ! -f "${data%/}.cas.json" ]; then
  echo "Jeu de données absent ($data) : le générer par tools/gen-data, puis l'importer dans l'application (voir README.md)" >&2
  exit 2
fi

mkdir -p test-results
export PW_JSON="test-results/playwright-$suite.json"
rm -f "$PW_JSON"
report="report-$suite.json"

npx playwright test "${dirs[@]/%//}" >&2
pw_exit=$?

node tools/report.mjs "$suite" "$PW_JSON" "$report" "$pw_exit"
code=$?
[ "$suite" = all ] && cp "$report" report.json
exit $code
