#!/usr/bin/env bash
# Exploitation de l'application Todo écrite en Lingot.
#   ./run.sh import <dossier>   vide la base puis charge les CSV de l'annexe C
#   ./run.sh start              sert l'application en production sur le port 8080, au premier plan
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
app="app"

case "${1:-}" in
  import)
    [ $# -eq 2 ] || { echo "usage: $0 import <dossier>" >&2; exit 2; }
    dir="$(cd "$2" && pwd)"
    cd "$here"
    rm -f data/todo.redb
    mkdir -p data
    exec lingot import "$app" --dir "$dir"
    ;;
  start)
    cd "$here"
    mkdir -p data
    exec lingot serve "$app"
    ;;
  *)
    echo "usage: $0 import <dossier> | start" >&2
    exit 2
    ;;
esac
