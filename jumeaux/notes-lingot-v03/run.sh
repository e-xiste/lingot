#!/usr/bin/env bash
# Notes en Lingot : ./run.sh import <dossier> | ./run.sh start
set -euo pipefail
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"

case "${1:-}" in
  import)
    src="$(cd "${2:?usage: run.sh import <dossier>}" && pwd)"
    rm -rf ./data/notes.redb ./data/.notes.redb.objects ./data/import-csv
    mkdir -p ./data
    python3 convert.py "$src" ./data/import-csv
    "$LINGOT" import app --dir ./data/import-csv
    rm -rf ./data/import-csv
    ;;
  start)
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
