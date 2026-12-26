#!/usr/bin/env bash
# Notes (Lingot). ./run.sh import <dossier> | ./run.sh start
# LINGOT : chemin du binaire lingot (défaut : lingot dans le PATH). PORT : défaut 8080.
set -euo pipefail
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"

case "${1:-}" in
  import)
    src="$(cd "${2:?usage: ./run.sh import <dossier>}" && pwd)"
    rm -rf ./data
    mkdir -p ./data/csv
    python3 outils/convertir.py "$src" ./data/csv
    "$LINGOT" import app --dir ./data/csv
    rm -rf ./data/csv
    ;;
  start)
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
