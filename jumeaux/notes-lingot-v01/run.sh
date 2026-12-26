#!/usr/bin/env bash
# Notes en Lingot. LINGOT : chemin du binaire (défaut : lingot) ; PORT : 8080.
set -euo pipefail
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"
PORT="${PORT:-8080}"

case "${1:-}" in
  import)
    [ $# -ge 2 ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    src="$(cd "$2" && pwd)"
    # Vide tout : base (sessions et jetons compris) et fichiers joints.
    rm -rf ./data
    mkdir -p ./data/import
    python3 tools/prepare_import.py "$src" ./data/import
    "$LINGOT" import app --dir ./data/import
    rm -rf ./data/import
    ;;
  start)
    exec "$LINGOT" serve app --port "$PORT"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
