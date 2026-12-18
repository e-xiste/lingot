#!/bin/sh
# Atlas (Lingot) : ./run.sh import <dossier> | ./run.sh start
# Binaire : variable LINGOT (défaut : lingot dans le PATH). Port : PORT (défaut 8080).
set -eu
here="$(pwd)"
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"
case "${1:-}" in
  import)
    src="${2:?usage: ./run.sh import <dossier>}"
    case "$src" in /*) ;; *) src="$here/$src" ;; esac
    tmp="data/import"
    rm -rf "$tmp" data/atlas.redb
    mkdir -p "$tmp"
    python3 tools/prep.py "$src" "$tmp"
    "$LINGOT" import app --dir "$tmp"
    rm -rf "$tmp"
    ;;
  start)
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
