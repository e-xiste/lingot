#!/usr/bin/env bash
# Fil (Lingot) : ./run.sh import <dossier> | ./run.sh start
# LINGOT : chemin du binaire lingot (défaut : lingot dans le PATH).
# PORT (8080), MAIL_URL (http://127.0.0.1:8099/mail), MAIL_KEY.
set -euo pipefail
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"
DEFAULT_MAIL_URL="http://127.0.0.1:8099/mail"

case "${1:-}" in
  import)
    src="${2:?usage: ./run.sh import <dossier>}"
    src="$(cd "$src" && pwd)"
    mkdir -p data
    rm -f data/fil.redb
    rm -rf data/import
    python3 import.py "$src" data/import
    "$LINGOT" import app --dir data/import
    rm -rf data/import
    # Sans compactage, les premières écritures après un gros import coûtent ~800 ms chacune.
    "$LINGOT" compact app
    ;;
  start)
    app=app
    url="${MAIL_URL:-$DEFAULT_MAIL_URL}"
    if [ "$url" != "$DEFAULT_MAIL_URL" ]; then
      # L'URL d'un effet est littérale dans la source : copie de l'application avec l'URL donnée.
      rm -rf data/app-run
      mkdir -p data
      cp -r app data/app-run
      sed -i "s#\"$DEFAULT_MAIL_URL\"#\"$url\"#" data/app-run/actions.lingot
      app=data/app-run
    fi
    export LINGOT_SECRET_MAIL_KEY="${MAIL_KEY:-dev-mail-key}"
    exec "$LINGOT" serve "$app" --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
