#!/usr/bin/env bash
# Notes en Lingot. LINGOT : chemin du binaire (défaut : lingot) ; PORT : 8080.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
LINGOT="${LINGOT:-lingot}"
cd "$HERE"
case "${1:-}" in
  import)
    [ -n "${2:-}" ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    SRC="$(cd "$2" && pwd)"
    rm -rf "$HERE/data"
    mkdir -p "$HERE/data"
    python3 "$HERE/tools/convert.py" "$SRC" "$HERE/data/import"
    "$LINGOT" import app --dir "$HERE/data/import"
    rm -rf "$HERE/data/import"
    ;;
  start)
    exec "$LINGOT" serve app --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
