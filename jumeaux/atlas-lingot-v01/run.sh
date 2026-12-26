#!/usr/bin/env bash
# ./run.sh import <dossier>  : vide la base, puis charge countries.csv et cities.csv
# ./run.sh start             : sert l'application au premier plan sur $PORT (8080)
# Le binaire Lingot est donné par $LINGOT (défaut : `lingot` du PATH).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$HERE/app"
LINGOT="${LINGOT:-lingot}"
case "${1:-}" in
  import)
    SRC="$(cd "${2:?usage: ./run.sh import <dossier>}" && pwd)"
    WORK="$(mktemp -d)"
    trap 'rm -rf -- "$WORK"' EXIT
    python3 "$HERE/prepare.py" "$SRC" "$WORK"
    mkdir -p "$APP/data"
    rm -f -- "$APP/data/atlas.redb"
    cd "$APP" && "$LINGOT" import . --dir "$WORK"
    ;;
  start)
    cd "$APP" && exec "$LINGOT" serve . --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
