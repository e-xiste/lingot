#!/usr/bin/env python3
"""Jeu d'essai au format de l'annexe C.

gen.py <dossier> <users> <notebooks> <members> <notes> <keywords> [big_members big_notes]
Le carnet 1 est le carnet très peuplé (big_members membres, big_notes notes).
Mot de passe de chaque compte : password<id>.
"""
import csv, os, random, sys

random.seed(7)
d = sys.argv[1]
U, B, M, N, K = map(int, sys.argv[2:7])
BIGM = int(sys.argv[7]) if len(sys.argv) > 7 else 0
BIGN = int(sys.argv[8]) if len(sys.argv) > 8 else 0
os.makedirs(d, exist_ok=True)
first = ["Ana", "Éloïse", "Zoé", "Øyvind", "Jean-Luc", "Ünal", "Chloé", "Bob", "Ångström", "李"]
words = ["réunion", "équipe", "oiseaux", "carnet", "projet", "budget", "été", "naïve", "café",
         "<b>gras</b>", "\"cité\"", "a,b", "plan", "idée", "rapport", "client", "zèbre", "Ölfass"]
kwv = ["réunion", "équipe", "urgent", "perso", "travail", "idée", "été", "à-faire", "q1", "q2",
       "lecture", "achat", "santé", "voyage", "π", "x_y"]


def w(name, header, rows):
    with open(os.path.join(d, name), "w", newline="", encoding="utf-8") as f:
        c = csv.writer(f, lineterminator="\n")
        c.writerow(header)
        c.writerows(rows)


w("users.csv", ["id", "email", "password", "name"],
  ([i, f"user{i}@example.test", f"password{i}", f"{random.choice(first)} Nom{i}, fils"] for i in range(1, U + 1)))


def ts(day, sec=0):
    return f"2026-{1 + day // 28:02d}-{1 + day % 28:02d}T{(sec // 3600) % 24:02d}:{(sec // 60) % 60:02d}:{sec % 60:02d}Z"


w("notebooks.csv", ["id", "name", "created_at"],
  ([i, f"Carnet {i} « {random.choice(words)} », n°{i}", ts(i % 300)] for i in range(1, B + 1)))

members = {}
rows = []
for nb in range(1, B + 1):
    owner = 1 if nb == 1 else random.randint(1, U)
    members[nb] = [owner]
    rows.append([nb, owner, "owner"])
# carnet 1 : BIGM membres
pool = list(range(2, U + 1))
random.shuffle(pool)
for uid in pool[:max(0, BIGM - 1)]:
    members[1].append(uid)
    rows.append([1, uid, random.choice(["editor", "reader"])])
while len(rows) < M:
    nb = random.randint(2, B)
    uid = random.randint(1, U)
    if uid in members[nb]:
        continue
    members[nb].append(uid)
    rows.append([nb, uid, random.choice(["editor", "reader"])])
w("members.csv", ["notebook_id", "user_id", "role"], rows)


def text(n):
    return " ".join(random.choice(words) for _ in range(n))


def notes():
    for i in range(1, N + 1):
        nb = 1 if i <= BIGN else random.randint(1, B)
        au = random.choice(members[nb])
        day = random.randint(0, 300)
        c = ts(day, random.randint(0, 86399))
        u = ts(min(day + random.randint(0, 20), 330), random.randint(0, 86399))
        if u < c:
            u = c
        body = text(random.randint(20, 80))
        if i % 7 == 0:
            body += "\nligne 2, avec \"guillemets\"\n<script>alert(1)</script>"
        rem = f"2026-{random.randint(1, 12):02d}-{random.randint(1, 28):02d}" if i % 5 == 0 else ""
        yield [i, nb, au, f"Note {i} : {text(3)}", body, "true" if i % 11 == 0 else "false", rem, c, u]


w("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned", "remind_on", "created_at", "updated_at"], notes())


def kws():
    seen = set()
    n = 0
    while n < K:
        nid = random.randint(1, N)
        wd = random.choice(kwv)
        if (nid, wd) in seen:
            continue
        seen.add((nid, wd))
        n += 1
        yield [nid, wd]


w("note_keywords.csv", ["note_id", "word"], kws())
