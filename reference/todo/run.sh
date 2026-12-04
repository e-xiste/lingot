#!/bin/sh
# Contrat d'exploitation du cahier des charges (section 3).
set -eu
cd "$(dirname "$0")"

case "${1:-}" in
  import)
    rm -rf data
    mkdir -p data
    lingot import app --dir "$2"
    ;;
  start)
    exec lingot serve app
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | start" >&2
    exit 2
    ;;
esac
