#!/bin/sh
# ./run.sh import <dossier> | ./run.sh start    (LINGOT : binaire, PORT : port, 8080 par défaut)
set -eu
usage() { echo "usage: $0 import <dossier> | start" >&2; exit 2; }
LINGOT=${LINGOT:-lingot}
command -v "$LINGOT" >/dev/null || { echo "binaire introuvable : $LINGOT (variable LINGOT)" >&2; exit 1; }

case "${1:-}" in
  import)
    [ $# -eq 2 ] && [ -f "$2/countries.csv" ] && [ -f "$2/cities.csv" ] || usage
    source=$(cd "$2" && pwd)
    cd "$(dirname "$0")"
    mkdir -p data
    work=$(mktemp -d data/import.XXXXXX)
    trap 'rm -rf "$work"' EXIT
    python3 -I prepare.py "$source" "$work"
    rm -rf data/atlas.redb data/atlas.redb.* data/.atlas.redb.*
    "$LINGOT" import app --dir "$work"
    ;;
  start)
    cd "$(dirname "$0")"
    mkdir -p data
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *) usage ;;
esac
