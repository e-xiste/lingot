"""Convertit les CSV de l'annexe C en un CSV par table de l'application.

notes.csv passe tel quel (ses colonnes sont celles de la table `notes`).
Les autres fichiers sont réécrits : identifiants des lignes de liaison,
compteurs (notes par carnet, notes par mot-clé), version 1 de chaque note.
"""
import csv
import os
import sys
from collections import Counter

csv.field_size_limit(1 << 30)
src, dst = sys.argv[1], sys.argv[2]


def rows(name):
    f = open(os.path.join(src, name), newline="", encoding="utf-8")
    r = csv.reader(f)
    head = next(r)
    return head, r


def writer(name, head):
    f = open(os.path.join(dst, name), "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(head)
    return f, w


# Comptes : auth_user (id, email, password) et profiles (nom affiché).
head, r = rows("users.csv")
i = {c: k for k, c in enumerate(head)}
fa, wa = writer("auth_user.csv", ["id", "email", "password"])
fp, wp = writer("profiles.csv", ["id", "user_id", "name"])
for row in r:
    uid = row[i["id"]]
    wa.writerow([uid, row[i["email"]].strip().lower(), row[i["password"]]])
    wp.writerow([uid, uid, row[i["name"]]])
fa.close()
fp.close()

# Notes : versions 1, carnet de chaque note, compteur par carnet.
head, r = rows("notes.csv")
i = {c: k for k, c in enumerate(head)}
ci, cn, ca, cu, cp = i["id"], i["notebook_id"], i["author_id"], i["updated_at"], i["pinned"]
note_nb = {}
per_nb = Counter()
fv, wv = writer("note_versions.csv", ["id", "note_id", "version", "author_id", "created_at"])
for row in r:
    nid, nb = row[ci], row[cn]
    note_nb[nid] = (nb, row[cp], row[cu])
    per_nb[nb] += 1
    wv.writerow([nid, nid, 1, row[ca], row[cu]])
fv.close()
total_notes = len(note_nb)
os.symlink(os.path.join(src, "notes.csv"), os.path.join(dst, "notes.csv"))

head, r = rows("notebooks.csv")
i = {c: k for k, c in enumerate(head)}
fb, wb = writer("notebooks.csv", ["id", "name", "created_at", "note_count"])
for row in r:
    wb.writerow([row[i["id"]], row[i["name"]], row[i["created_at"]], per_nb.get(row[i["id"]], 0)])
fb.close()

head, r = rows("members.csv")
i = {c: k for k, c in enumerate(head)}
fm, wm = writer("members.csv", ["id", "notebook_id", "user_id", "role"])
for k, row in enumerate(r, 1):
    wm.writerow([k, row[i["notebook_id"]], row[i["user_id"]], row[i["role"]]])
fm.close()

head, r = rows("note_keywords.csv")
i = {c: k for k, c in enumerate(head)}
counts = Counter()
fk, wk = writer("note_keywords.csv", ["id", "note_id", "notebook_id", "word", "pinned", "updated_at"])
for k, row in enumerate(r, 1):
    nid, word = row[i["note_id"]], row[i["word"]]
    nb, pinned, updated = note_nb[nid]
    counts[(nb, word)] += 1
    wk.writerow([k, nid, nb, word, pinned, updated])
fk.close()

fc, wc = writer("kw_counts.csv", ["id", "notebook_id", "word", "n"])
for k, ((nb, word), n) in enumerate(sorted(counts.items(), key=lambda x: (int(x[0][0]), x[0][1])), 1):
    wc.writerow([k, nb, word, n])
fc.close()

fs, ws = writer("app_stats.csv", ["id", "notes"])
ws.writerow([1, total_notes])
fs.close()
