#!/bin/sh
# Réservations (Lingot) : ./run.sh import <dossier> | ./run.sh start
# LINGOT : chemin du binaire lingot (défaut : lingot du PATH). PORT : port d'écoute (défaut 8080).
set -eu
cd "$(dirname "$0")"
LINGOT="${LINGOT:-lingot}"
PORT="${PORT:-8080}"

case "${1:-}" in
import)
  src="${2:?usage: ./run.sh import <dossier>}"
  # Tout vider : base, pièces jointes (magasin d'objets), boîte d'envoi, jetons, sessions.
  # Le verrou reste en place : un serveur qui finit de s'arrêter le tient encore, et
  # `lingot import` attend sa libération. Tout le reste de data/ est supprimé.
  mkdir -p data
  wipe() {
    for f in data/* data/.[!.]*; do
      case "$f" in
        *.lock) ;;
        *) [ -e "$f" ] || [ -L "$f" ] || continue; rm -rf -- "$f" || return 1 ;;
      esac
    done
  }
  wipe 2>/dev/null || { sleep 1; wipe 2>/dev/null; } || { sleep 2; wipe; }
  mkdir -p data/import
  python3 - "$src" data/import <<'PY'
import csv, os, sys
src, out = sys.argv[1], sys.argv[2]
first_staff = None
names = {}
with open(os.path.join(src, "users.csv"), newline="", encoding="utf-8") as f, \
     open(os.path.join(out, "auth_user.csv"), "w", newline="", encoding="utf-8") as fa, \
     open(os.path.join(out, "profiles.csv"), "w", newline="", encoding="utf-8") as fp:
    r = csv.DictReader(f)
    wa, wp = csv.writer(fa), csv.writer(fp)
    wa.writerow(["id", "email", "password"])
    wp.writerow(["id", "user_id", "name", "role"])
    for u in r:
        wa.writerow([u["id"], u["email"], u["password"]])
        wp.writerow([u["id"], u["id"], u["name"], u["role"]])
        names[u["id"]] = u["name"].lower()
        if u["role"] == "staff" and (first_staff is None or int(u["id"]) < first_staff):
            first_staff = int(u["id"])
with open(os.path.join(out, "defaults.csv"), "w", newline="") as f:
    f.write("id,first_staff_id\n1,%s\n" % ("" if first_staff is None else first_staff))
# bookings.csv repris tel quel, plus la clé de recherche (nom du client en minuscules).
# Utilisations d'un code : nombre de lignes de bookings.csv qui le citent.
uses = {}
with open(os.path.join(src, "bookings.csv"), newline="", encoding="utf-8") as f, \
     open(os.path.join(out, "bookings.csv"), "w", newline="", encoding="utf-8") as fo:
    r = csv.reader(f)
    w = csv.writer(fo)
    head = next(r)
    ic, iu = head.index("code_id"), head.index("client_id")
    w.writerow(head + ["client_key"])
    for row in r:
        c = row[ic]
        if c:
            uses[c] = uses.get(c, 0) + 1
        row.append(names.get(row[iu], ""))
        w.writerow(row)
with open(os.path.join(src, "codes.csv"), newline="", encoding="utf-8") as f, \
     open(os.path.join(out, "codes.csv"), "w", newline="", encoding="utf-8") as fo:
    r = csv.reader(f)
    w = csv.writer(fo)
    w.writerow(next(r) + ["uses"])
    for row in r:
        w.writerow(row + [uses.get(row[0], 0)])
os.symlink(os.path.abspath(os.path.join(src, "services.csv")), os.path.join(out, "services.csv"))
PY
  "$LINGOT" import app --dir data/import
  rm -rf data/import
  ;;
start)
  mkdir -p data
  if [ "$PORT" != "8080" ]; then
    # Le port se lit dans lingot.toml : copie de l'application avec le port demandé.
    rm -rf "data/app-$PORT"
    cp -R app "data/app-$PORT"
    sed -i "s/^port = 8080$/port = $PORT/" "data/app-$PORT/lingot.toml"
    exec "$LINGOT" serve "data/app-$PORT"
  fi
  exec "$LINGOT" serve app
  ;;
*)
  echo "usage: ./run.sh import <dossier> | ./run.sh start" >&2
  exit 2
  ;;
esac
