#!/bin/sh
# Todo en Lingot.  ./run.sh import <dossier> | ./run.sh start
# LINGOT : chemin du binaire lingot (défaut : lingot dans le PATH).
# PORT   : port d'écoute (défaut 8080).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
LINGOT=${LINGOT:-lingot}
PORT=${PORT:-8080}
APP="$HERE/app"
# [data] path est relatif au dossier de lancement : on se place dans la livraison.
cd "$HERE"
case "${1:-}" in
  import)
    [ $# -eq 2 ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    SRC=$(cd "$2" && pwd)
    mkdir -p "$HERE/data"
    rm -f "$HERE/data/todo.redb"
    "$LINGOT" import "$APP" --dir "$SRC"
    ;;
  start)
    mkdir -p "$HERE/data"
    if [ ! -f "$HERE/data/todo.redb" ]; then :; else "$LINGOT" migrate "$APP" >/dev/null 2>&1 || true; fi
    exec "$LINGOT" serve "$APP" --port "$PORT"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2; exit 2 ;;
esac
