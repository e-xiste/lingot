#!/usr/bin/env bash
# Réservations (Lingot) : ./run.sh import <dossier> | ./run.sh start
# Variables : LINGOT (binaire, défaut « lingot »), PORT (défaut 8080), TEST_TOKEN.
set -euo pipefail
LINGOT="${LINGOT:-lingot}"
PORT="${PORT:-8080}"
case "${1:-}" in
  import)
    [ -n "${2:-}" ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    src="$(cd "$2" && pwd)"
    cd "$(dirname "$0")"
    rm -rf ./data
    mkdir -p ./data/import
    python3 tools/convert.py "$src" ./data/import
    "$LINGOT" import app --dir ./data/import
    rm -rf ./data/import
    ;;
  start)
    cd "$(dirname "$0")"
    mkdir -p ./data
    exec "$LINGOT" serve app --port "$PORT"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
