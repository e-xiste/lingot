#!/usr/bin/env bash
# Emballage de la livraison Symfony du POC (poc/b) pour la mesure comparée.
#   emballage-symfony.sh preparer          copie de poc/b, FrankenPHP 1.14.1, vendor/ (Composer), image postgres:18
#   emballage-symfony.sh base-neuve        supprime la base, puis la relance vide (hors chronométrage de l'import)
#   emballage-symfony.sh import <dossier>  ./run.sh import de la livraison
#   emballage-symfony.sh start             ./run.sh start de la livraison (au premier plan)
#   emballage-symfony.sh arreter-base      arrête le conteneur PostgreSQL (données gardées)
#   emballage-symfony.sh liberer           supprime le conteneur et le volume
#
# poc/b est gelé : on en sert une copie, faite dans mesures/comparer/.travail/livraison-todo-symfony/,
# lancée par le run.sh de la livraison lui-même. Rien n'y est changé : le conteneur, le volume et les
# ports passent par les variables que run.sh lit (PG_CONTAINER, PG_VOLUME, PG_PORT, PORT), et
# l'adresse de la base par DATABASE_URL (une variable d'environnement l'emporte sur app/.env, qui
# vise le port 5433 du POC). Le binaire FrankenPHP et vendor/ ne sont pas dans le dépôt
# (LIVRAISON.md : FrankenPHP 1.14.1, dépendances Composer --no-dev, chargeur de classes optimisé).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
SRC="$REPO/poc/b"
WORK="$REPO/mesures/comparer/.travail/livraison-todo-symfony"
FRANKEN_VERSION="1.14.1"

export PG_CONTAINER="${PG_CONTAINER:-jumeau-todo-pg}"
export PG_VOLUME="${PG_VOLUME:-jumeau-todo-pgdata}"
export PG_PORT="${PG_PORT:-5440}"
export PG_IMAGE="${PG_IMAGE:-postgres:18}"
export PORT="${PORT:?PORT : port à écouter}"
export DATABASE_URL="postgresql://app:app@127.0.0.1:$PG_PORT/app?serverVersion=18&charset=utf8"

preparer() {
    mkdir -p "$WORK/bin"
    # Sources suivies de poc/b (rien d'autre n'y est) ; vendor/, var/ et bin/frankenphp de la copie restent.
    (cd "$REPO" && git ls-files -z poc/b) | while IFS= read -r -d '' f; do
        rel="${f#poc/b/}"
        mkdir -p "$WORK/$(dirname "$rel")"
        cp -p "$REPO/$f" "$WORK/$rel"
    done
    if [ ! -x "$WORK/bin/frankenphp" ]; then
        echo "Téléchargement de FrankenPHP $FRANKEN_VERSION" >&2
        curl -fsSL -o "$WORK/bin/frankenphp.tmp" "https://github.com/php/frankenphp/releases/download/v$FRANKEN_VERSION/frankenphp-linux-$(uname -m)"
        chmod +x "$WORK/bin/frankenphp.tmp" && mv "$WORK/bin/frankenphp.tmp" "$WORK/bin/frankenphp"
    fi
    if [ ! -f "$WORK/app/vendor/autoload_runtime.php" ]; then
        (cd "$WORK/app" && composer install --no-dev --optimize-autoloader --no-scripts --no-interaction --quiet)
    fi
    docker image inspect "$PG_IMAGE" >/dev/null 2>&1 || docker pull -q "$PG_IMAGE" >/dev/null
}

liberer() {
    docker rm -f "$PG_CONTAINER" >/dev/null 2>&1 || true
    docker volume rm -f "$PG_VOLUME" >/dev/null 2>&1 || true
}

base_neuve() {
    liberer
    # ensure_db de run.sh, repris tel quel du fichier de la livraison (même conteneur, mêmes réglages).
    log() { printf '[emballage %s] %s\n' "$(date +%T)" "$*" >&2; }
    eval "$(sed -n '/^ensure_db() {/,/^}/p' "$WORK/run.sh")"
    ensure_db
}

case "${1:-}" in
    preparer) preparer ;;
    base-neuve) base_neuve ;;
    import) shift; exec "$WORK/run.sh" import "$@" ;;
    start) exec "$WORK/run.sh" start ;;
    arreter-base) docker stop "$PG_CONTAINER" >/dev/null 2>&1 || true ;;
    liberer) liberer ;;
    *) echo "usage: emballage-symfony.sh preparer | base-neuve | import <dossier> | start | arreter-base | liberer" >&2; exit 2 ;;
esac
