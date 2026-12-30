#!/usr/bin/env bash
# Fil en Lingot : ./run.sh import <dossier> | ./run.sh start
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"
LINGOT="${LINGOT:-lingot}"
DATA="$HERE/data"

case "${1:-}" in
  import)
    SRC="$(cd "${2:?usage: ./run.sh import <dossier>}" && pwd)"
    mkdir -p "$DATA"
    rm -f "$DATA/fil.redb" "$DATA"/fil.redb.*
    WORK="$(mktemp -d "$DATA/import.XXXXXX")"
    trap 'rm -rf -- "$WORK"' EXIT
    python3 "$HERE/tools/convert.py" "$SRC" "$WORK"
    "$LINGOT" import "$HERE/app" --dir "$WORK"
    ;;
  start)
    mkdir -p "$DATA"
    # L'effet poste vers {origin:MAIL}/mail : l'origine est MAIL_URL sans son dernier segment.
    MAIL_URL="${MAIL_URL:-http://127.0.0.1:8099/mail}"
    case "$MAIL_URL" in
      */mail) export LINGOT_ORIGIN_MAIL="${MAIL_URL%/mail}" ;;
      *) echo "run.sh: MAIL_URL doit finir par /mail (reçu : $MAIL_URL)" >&2; exit 2 ;;
    esac
    export LINGOT_SECRET_MAIL_KEY="${MAIL_KEY:-unset}"
    export FIL_OPERATOR_TOKEN="${FIL_OPERATOR_TOKEN:-$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')}"
    exec "$LINGOT" serve "$HERE/app" --port "${PORT:-8080}"
    ;;
  *)
    echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
    exit 2
    ;;
esac
