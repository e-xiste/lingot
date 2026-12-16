"""Fabrique un jeu de données au format de l'annexe C (essais).

python3 gen.py <dossier> petit|grand
"""
import csv
import os
import random
import sys

out, size = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
rnd = random.Random(7)
if size == "petit":
    U, B, M, N, K, BIG_M, BIG_N = 40, 30, 120, 500, 800, 10, 100
else:
    U, B, M, N, K, BIG_M, BIG_N = 50_000, 100_000, 300_000, 1_000_000, 1_500_000, 5_000, 200_000
WORDS = ("carnet oiseaux réunion équipe projet budget plage montagne rivière jardin "
         "cuisine voyage lecture musique travail école santé sport vélo marché").split()
KW = ["réunion", "équipe", "urgent", "idée", "todo", "perso", "travail", "2027", "à-lire", "z_fin"]


def w(name, head, it):
    with open(os.path.join(out, name), "w", newline="", encoding="utf-8") as f:
        c = csv.writer(f, lineterminator="\n")
        c.writerow(head)
        c.writerows(it)


w("users.csv", ["id", "email", "password", "name"],
  ((u, f"user{u}@example.test", f"password{u}", f"Utilisateur {u}") for u in range(1, U + 1)))
w("notebooks.csv", ["id", "name", "created_at"],
  ((b, f"Carnet {b}, \"n°{b}\"", f"2026-0{1 + b % 9}-0{1 + b % 9}T09:00:00Z") for b in range(1, B + 1)))

members = {}  # notebook -> list of users
rows = []
for b in range(1, B + 1):
    owner = 1 + (b * 7919) % U
    members[b] = [owner]
    rows.append((b, owner, "owner"))
big = 1
need = M - len(rows)
# Le grand carnet : BIG_M membres.
pool = [u for u in range(1, U + 1) if u != members[big][0]]
for u in pool[:BIG_M - 1]:
    members[big].append(u)
    rows.append((big, u, rnd.choice(["editor", "reader"])))
need = M - len(rows)
while need > 0:
    b = rnd.randint(2, B)
    u = rnd.randint(1, U)
    if u in members[b]:
        continue
    members[b].append(u)
    rows.append((b, u, rnd.choice(["editor", "reader"])))
    need -= 1
w("members.csv", ["notebook_id", "user_id", "role"], rows)


def notes():
    for n in range(1, N + 1):
        b = big if n <= BIG_N else rnd.randint(1, B)
        author = rnd.choice(members[b])
        title = " ".join(rnd.choice(WORDS) for _ in range(3)).capitalize() + f" {n}"
        body = " ".join(rnd.choice(WORDS) for _ in range(60))[:400]
        if n % 50 == 0:
            body += "\nLigne deux, avec <b>balise</b> & \"guillemets\""
        pinned = "true" if n % 17 == 0 else "false"
        remind = f"2026-{1 + n % 12:02d}-{1 + n % 28:02d}" if n % 9 == 0 else ""
        created = f"2026-0{1 + n % 9}-1{n % 10}T10:{n % 60:02d}:00Z"
        updated = f"2026-1{n % 2}-1{n % 10}T11:{n % 60:02d}:{n % 60:02d}Z"
        yield (n, b, author, title, body, pinned, remind, created, updated)


w("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned", "remind_on",
                "created_at", "updated_at"], notes())


def kws():
    done = 0
    n = 1
    while done < K:
        for word in rnd.sample(KW, 1 + (n % 3)):
            if done < K:
                yield (n, word)
                done += 1
        n = n % N + 1
        if n == 1:
            break


w("note_keywords.csv", ["note_id", "word"], kws())
