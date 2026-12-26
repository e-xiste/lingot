#!/bin/sh
# Atlas (Lingot) : ./run.sh import <dossier> | ./run.sh start
# LINGOT : chemin du binaire lingot (défaut : lingot dans le PATH). PORT : port (8080).
set -eu
LINGOT="${LINGOT:-lingot}"
case "${1:-}" in
  import)
    src="$(cd "${2:?usage: ./run.sh import <dossier>}" && pwd)"
    cd "$(dirname "$0")"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    python3 tools/prep.py "$src" "$tmp"
    rm -f data/atlas.redb data/atlas.redb.wal
    mkdir -p data
    "$LINGOT" import app --dir "$tmp"
    ;;
  start)
    cd "$(dirname "$0")"
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
