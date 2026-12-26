#!/usr/bin/env python3
"""Jeu d'essai au format de l'annexe C.
Usage : generer.py <dossier> <users> <notebooks> <members> <notes> <keywords> [<membres du gros carnet> <notes du gros carnet>]"""
import csv
import os
import random
import sys

out = sys.argv[1]
U, B, M, N, K = (int(x) for x in sys.argv[2:7])
BIG_M = int(sys.argv[7]) if len(sys.argv) > 7 else 0
BIG_N = int(sys.argv[8]) if len(sys.argv) > 8 else 0
rnd = random.Random(42)
os.makedirs(out, exist_ok=True)

FIRST = ["Ana", "Éloïse", "Zoé", "Jérôme", "Œdipe", "Ægir", "Iñès", "Björn", "Chloé", "Noël"]
LAST = ["Petit", "Lefèvre", "O'Brien", "Durand, fils", "Müller", "Ça \"Va\"", "<b>Gras</b>", "Ñúñez"]
WORDS = ("réunion équipe oiseaux carnet projet budget été hiver café crème déjà vu naïve "
         "garçon façade cœur œuvre über straße idée plan liste courses voyage lecture "
         "musique jardin cuisine sport travail famille santé école banque").split()
KWS = ["réunion", "équipe", "projet", "été", "urgent", "idée", "perso", "travail", "a-faire", "x_1",
       "lecture", "voyage", "café", "cuisine", "sport", "jardin", "santé", "banque", "musique", "école"]


def w(name, header, it):
    with open(f"{out}/{name}", "w", newline="", encoding="utf-8") as f:
        c = csv.writer(f, lineterminator="\n")
        c.writerow(header)
        for row in it:
            c.writerow(row)


def ts(day):
    return f"2026-{1 + day // 28:02d}-{1 + day % 28:02d}T{rnd.randrange(24):02d}:{rnd.randrange(60):02d}:{rnd.randrange(60):02d}Z"


w("users.csv", ["id", "email", "password", "name"],
  ((i, f"user{i}@example.test" if i > 3 else ["ana@example.test", "Ben@Example.test", "chloé@example.test"][i - 1],
    f"motdepasse{i}", f"{FIRST[i % len(FIRST)]} {LAST[i % len(LAST)]}") for i in range(1, U + 1)))

names = ["Projet", "Réunions, équipe", "Idées \"folles\"", "<i>Courses</i>", "Été 2026", "Zèbre", "apple", "Árbol"]
w("notebooks.csv", ["id", "name", "created_at"],
  ((i, f"{names[i % len(names)]} {i}", ts(rnd.randrange(300))) for i in range(1, B + 1)))

# Membres : un owner par carnet, le gros carnet (n° 1) a BIG_M membres.
members = {}
rows = []
for b in range(1, B + 1):
    owner = 1 if b == 1 else rnd.randrange(1, U + 1)
    members[b] = [owner]
    rows.append((b, owner, "owner"))
big_users = list(range(2, min(U, BIG_M) + 1))
for u in big_users:
    members[1].append(u)
    rows.append((1, u, "editor" if u % 3 == 0 else "reader"))
while len(rows) < M:
    b = rnd.randrange(2, B + 1) if B > 1 else 1
    u = rnd.randrange(1, U + 1)
    if u in members[b]:
        continue
    members[b].append(u)
    rows.append((b, u, rnd.choice(["editor", "reader"])))
w("members.csv", ["notebook_id", "user_id", "role"], rows)


def text(n):
    return " ".join(rnd.choice(WORDS) for _ in range(n))


def notes():
    for i in range(1, N + 1):
        b = 1 if i <= BIG_N else rnd.randrange(1, B + 1)
        editors = [u for u, in [(x,) for x in members[b]]]
        author = editors[0] if i % 2 else rnd.choice(editors)
        created = rnd.randrange(300)
        title = text(rnd.randrange(1, 6)).capitalize()
        if i % 17 == 0:
            title = f"Titre, avec \"guillemets\" et <script>alert(1)</script> n°{i}"
        body = text(rnd.randrange(40, 90))
        if i % 5 == 0:
            body += "\nDeuxième ligne, avec virgule.\nTroisième « ligne » & <b>balise</b>"
        remind = f"2026-{rnd.randrange(1, 13):02d}-{rnd.randrange(1, 29):02d}" if i % 4 == 0 else ""
        c = ts(created)
        u = ts(created + rnd.randrange(0, 20))
        if u < c:
            u = c
        yield (i, b, author, title, body, "true" if i % 11 == 0 else "false", remind, c, u)


w("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned", "remind_on", "created_at", "updated_at"], notes())


def kws():
    seen = set()
    n = 0
    while n < K:
        note = rnd.randrange(1, N + 1)
        word = rnd.choice(KWS)
        if (note, word) in seen:
            continue
        seen.add((note, word))
        n += 1
        yield (note, word)


w("note_keywords.csv", ["note_id", "word"], kws())
