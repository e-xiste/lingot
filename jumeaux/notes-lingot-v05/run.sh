#!/usr/bin/env bash
# Notes (Lingot) : ./run.sh import <dossier> | ./run.sh start
# Binaire : variable LINGOT (défaut : lingot dans le PATH). Port : PORT (défaut 8080).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
LINGOT="${LINGOT:-lingot}"
cd "$HERE"
case "${1:-}" in
  import)
    [ -n "${2:-}" ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    SRC="$(cd "$2" && pwd)"
    rm -rf "$HERE/data"
    mkdir -p "$HERE/data/csv"
    python3 "$HERE/import.py" "$SRC" "$HERE/data/csv"
    "$LINGOT" import app --dir data/csv
    rm -rf "$HERE/data/csv"
    ;;
  start)
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
