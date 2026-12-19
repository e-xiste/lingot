#!/bin/sh
# Emballage de la livraison Lingot du POC (poc/a) pour la mesure comparée.
#   emballage-lingot.sh import <dossier> | start
# poc/a est gelé : on en sert une copie, faite dans mesures/comparer/.travail/livraison-todo-lingot/,
# où seul le port de lingot.toml change (le port se lit dans ce fichier). La copie est lancée par le
# run.sh de la livraison lui-même, avec le binaire LINGOT placé en tête du PATH sous le nom `lingot`
# (run.sh appelle `lingot` du PATH). La base est donc data/todo.redb dans la copie.
# LINGOT : chemin du binaire (exigé). PORT : port à écouter (exigé).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
SRC="$REPO/poc/a"
WORK="$REPO/mesures/comparer/.travail/livraison-todo-lingot"
: "${LINGOT:?LINGOT : chemin du binaire lingot}"
: "${PORT:?PORT : port à écouter}"

copie() {
  mkdir -p "$WORK/bin" "$WORK/data"
  rm -rf "$WORK/app"
  cp -R "$SRC/app" "$WORK/app"
  cp "$SRC/run.sh" "$WORK/run.sh"
  sed -i "s/^port = 8080$/port = $PORT/" "$WORK/app/lingot.toml"
  grep -q "^port = $PORT\$" "$WORK/app/lingot.toml" || { echo "port introuvable dans lingot.toml" >&2; exit 1; }
  ln -sf "$(readlink -f "$LINGOT")" "$WORK/bin/lingot"
}

case "${1:-}" in
import)
  dir="$(cd "${2:?usage: emballage-lingot.sh import <dossier>}" && pwd)"
  copie
  PATH="$WORK/bin:$PATH" exec "$WORK/run.sh" import "$dir"
  ;;
start)
  copie
  PATH="$WORK/bin:$PATH" exec "$WORK/run.sh" start
  ;;
*)
  echo "usage: emballage-lingot.sh import <dossier> | start" >&2
  exit 2
  ;;
esac
