#!/usr/bin/env bash
# Atlas (Lingot). Binaire : $LINGOT (défaut : lingot dans le PATH). Port : $PORT (défaut 8080).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LINGOT="${LINGOT:-lingot}"
APP="$HERE/app"
cd "$HERE"   # [data] path est relatif au dossier de lancement : data/atlas.redb

case "${1:-}" in
  import)
    SRC="${2:?usage: run.sh import <dossier>}"
    SRC="$(cd "$SRC" && pwd)"
    TMP="$(mktemp -d)"
    trap 'rm -rf -- "$TMP"' EXIT
    python3 "$HERE/prep.py" "$SRC" "$TMP"
    rm -rf -- "$HERE/data"
    mkdir -p "$HERE/data"
    "$LINGOT" import "$APP" --dir "$TMP"
    "$LINGOT" compact "$APP" >/dev/null 2>&1 || true
    ;;
  start)
    exec "$LINGOT" serve "$APP" --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
