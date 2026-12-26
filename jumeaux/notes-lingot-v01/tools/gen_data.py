#!/usr/bin/env python3
"""Jeu d'essai au format de l'annexe C.
gen_data.py <dossier> <users> <notebooks> <members> <notes> <keywords> <big_members> <big_notes>
Le carnet 1 est le carnet très peuplé. Mot de passe de l'utilisateur i : pass-<i>-word."""
import csv, os, random, sys

out = sys.argv[1]
U, NB, M, N, K, BM, BN = map(int, sys.argv[2:9])
os.makedirs(out, exist_ok=True)
rnd = random.Random(42)
first = ["Ana", "Éloïse", "Zoé", "Noël", "Chloé", "Jean-Luc", "Ægir", "Ïsa", "Björn", "Léa"]
last = ["Petit", "Dupré", "O'Brien", "Müller", "Gonçalves", "Durand", "Ñúñez", "Lefèvre"]
words = ("réunion équipe projet budget oiseaux carnet idée urgent client facture plan "
         "voyage été hiver forêt café lecture code rust lingot test données mesure").split()
lorem = ("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor "
         "incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud "
         "exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Été, forêt, "
         "oiseaux, «guillemets» et <b>balisage</b> & \"citations\".").split()

def w(name, head, rows):
    with open(os.path.join(out, name), "w", newline="", encoding="utf-8") as f:
        c = csv.writer(f, lineterminator="\n")
        c.writerow(head)
        c.writerows(rows)

def ts(d):
    return "2026-%02d-%02dT%02d:%02d:%02dZ" % (1 + d % 11, 1 + d % 27, d % 24, d % 60, (d * 7) % 60)

w("users.csv", ["id", "email", "password", "name"],
  ((i, "user%d@example.test" % i, "pass-%d-word" % i,
    "%s %s" % (first[i % len(first)], last[i % len(last)])) for i in range(1, U + 1)))
w("notebooks.csv", ["id", "name", "created_at"],
  ((i, ["Carnet, « %d »" % i, "Projet <i>%d</i>" % i, "Été %d" % i, "Zèbre \"%d\"" % i][i % 4], ts(i))
   for i in range(1, NB + 1)))

members = {}
for nb in range(1, NB + 1):
    owner = 1 + (nb * 7) % U
    members[nb] = {owner: "owner"}
# Carnet 1 : BM membres.
for u in rnd.sample(range(1, U + 1), min(BM, U)):
    members[1].setdefault(u, "editor" if u % 3 else "reader")
total = sum(len(v) for v in members.values())
while total < M:
    nb = rnd.randint(2, NB) if NB > 1 else 1
    u = rnd.randint(1, U)
    if u not in members[nb]:
        members[nb][u] = rnd.choice(["editor", "reader"])
        total += 1
# Utilisateurs 1 à 3 : rôles connus dans le carnet 1.
members[1].update({2: "editor", 3: "reader"})
if members[1].get(1) != "owner":
    o = [u for u, r in members[1].items() if r == "owner"][0]
    members[1][o] = "editor"
    members[1][1] = "owner"
w("members.csv", ["notebook_id", "user_id", "role"],
  ((nb, u, r) for nb, d in members.items() for u, r in d.items()))
writers = {nb: [u for u, r in d.items() if r != "reader"] for nb, d in members.items()}

def notes():
    for i in range(1, N + 1):
        nb = 1 if i <= BN else rnd.randint(1, NB)
        a = rnd.choice(writers[nb])
        title = " ".join(rnd.choice(words) for _ in range(3)).capitalize()
        if i % 50 == 0:
            title = 'Titre, avec "guillemets" et <script>alert(1)</script>'
        body = " ".join(rnd.choice(lorem) for _ in range(rnd.randint(40, 80)))
        if i % 7 == 0:
            body += "\nLigne deux, avec une virgule.\nLigne trois."
        c = rnd.randint(0, 10000000)
        u = c + rnd.randint(0, 1000000)
        pinned = "true" if i % 17 == 0 else "false"
        remind = "2026-%02d-%02d" % (1 + i % 12, 1 + i % 28) if i % 9 == 0 else ""
        yield (i, nb, a, title, body, pinned, remind, ts(c // 100), ts(u // 100) if False else "2026-12-%02dT%02d:%02d:%02dZ" % (1 + u % 20, u % 24, u % 60, i % 60))
w("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned", "remind_on", "created_at", "updated_at"], notes())

seen = set()
def kws():
    n = 0
    while n < K:
        nid = rnd.randint(1, N)
        wd = rnd.choice(words)
        if (nid, wd) in seen:
            continue
        seen.add((nid, wd))
        n += 1
        yield (nid, wd)
w("note_keywords.csv", ["note_id", "word"], kws())
