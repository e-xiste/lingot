#!/usr/bin/env python3
"""Generates CSV files in the format of annex C. Usage: gen.py <dir> small|large"""
import csv, os, random, sys
from datetime import datetime, timedelta, timezone

out, size = sys.argv[1], sys.argv[2]
N = dict(small=(40, 30, 120, 500, 800, 10, 50), large=(50_000, 100_000, 300_000, 1_000_000, 1_500_000, 5_000, 200_000))[size]
users, notebooks, members, notes, keywords, big_members, big_notes = N
rnd = random.Random(42)
os.makedirs(out, exist_ok=True)
WORDS = ("carnet oiseaux réunion équipe projet budget idée tâche liste courses voyage Été hiver plan code test "
         "serveur données client facture rendez-vous médecin école livre film musique jardin cuisine recette "
         "Élan naïve garçon cœur über straße ñandú ça déjà là où été").split()
KW = sorted({w.lower().replace("'", "") for w in WORDS if len(w) <= 30} | {f"tag{i}" for i in range(150)} | {"a_b", "x-y", "ünï"})
t0 = datetime(2025, 1, 1, tzinfo=timezone.utc)
def inst(dt): return dt.strftime("%Y-%m-%dT%H:%M:%SZ")
def text(n):
    s = []
    while sum(len(w) + 1 for w in s) < n:
        w = rnd.choice(WORDS)
        r = rnd.random()
        if r < 0.03: w += ","
        elif r < 0.04: w = '"' + w + '"'
        elif r < 0.06: w += "\n"
        s.append(w)
    return " ".join(s).strip()

def w(name, header, rows):
    with open(os.path.join(out, name), "w", newline="", encoding="utf-8") as f:
        c = csv.writer(f, lineterminator="\n")
        c.writerow(header)
        c.writerows(rows)

w("users.csv", ["id", "email", "password", "name"],
  ((i, f"user{i}@example.test", f"password-{i}", f"User {i}" + (', "Jr"' if i % 97 == 0 else "")) for i in range(1, users + 1)))
w("notebooks.csv", ["id", "name", "created_at"],
  ((i, ("Big notebook" if i == 1 else f"{rnd.choice(WORDS).capitalize()} {i}"), inst(t0 + timedelta(seconds=i * 60))) for i in range(1, notebooks + 1)))

mem = {}  # notebook -> list of (user, role)
pairs = set()
def add(nb, u, role):
    if (nb, u) in pairs: return False
    pairs.add((nb, u)); mem.setdefault(nb, []).append((u, role)); return True
for nb in range(1, notebooks + 1):
    add(nb, rnd.randint(1, users), "owner")
for u in range(1, users + 1):
    if len(mem[1]) >= big_members: break
    add(1, u, rnd.choice(["editor", "reader"]))
while len(pairs) < members:
    add(rnd.randint(2, notebooks), rnd.randint(1, users), rnd.choice(["editor", "reader"]))
w("members.csv", ["notebook_id", "user_id", "role"], ((nb, u, r) for nb, l in mem.items() for u, r in l))

kw_left = keywords
def note_rows():
    global kw_left
    for i in range(1, notes + 1):
        nb = 1 if i <= big_notes else rnd.randint(2, notebooks)
        author = rnd.choice(mem[nb])[0]
        c = t0 + timedelta(seconds=rnd.randint(0, 600 * 86400))
        u = c + timedelta(seconds=rnd.choice([0, 0, rnd.randint(1, 86400 * 30)]))
        remind = (t0 + timedelta(days=rnd.randint(0, 900))).strftime("%Y-%m-%d") if rnd.random() < 0.1 else ""
        body = "" if rnd.random() < 0.01 else text(rnd.randint(150, 650))
        yield (i, nb, author, text(rnd.randint(10, 60))[:120].strip() or "Note", body,
               "true" if rnd.random() < 0.05 else "false", remind, inst(c), inst(u))
w("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned", "remind_on", "created_at", "updated_at"], note_rows())
per = keywords / notes
def kw_rows():
    left = keywords
    for i in range(1, notes + 1):
        k = min(left, int(per) + (1 if rnd.random() < per - int(per) else 0))
        for word in rnd.sample(KW, k):
            yield (i, word)
        left -= k
w("note_keywords.csv", ["note_id", "word"], kw_rows())
