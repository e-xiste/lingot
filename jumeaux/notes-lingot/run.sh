#!/usr/bin/env bash
# Notes (Lingot). Usage : ./run.sh import <dossier> | ./run.sh start
# Binaire : $LINGOT (défaut : lingot dans le PATH). Port : $PORT (défaut 8080).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
LINGOT="${LINGOT:-lingot}"
PORT="${PORT:-8080}"
cd "$here"

case "${1:-}" in
  import)
    [ $# -eq 2 ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    src="$(cd "$2" && pwd)"
    # Vide tout : base (comptes, sessions, jetons) et fichiers joints.
    rm -rf "$here/data"
    mkdir -p "$here/data/csv"
    python3 "$here/outils/prep.py" "$src" "$here/data/csv"
    "$LINGOT" import app --dir "$here/data/csv"
    rm -rf "$here/data/csv"
    ;;
  start)
    exec "$LINGOT" serve app --port "$PORT"
    ;;
  *)
    echo "usage: $0 import <dossier> | $0 start" >&2
    exit 2
    ;;
esac
