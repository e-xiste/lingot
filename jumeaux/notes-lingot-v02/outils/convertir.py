#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C en un CSV par table de l'application
(format de `lingot import`). Usage : convertir.py <dossier source> <dossier cible>."""
import csv
import sys
from collections import Counter

src, dst = sys.argv[1], sys.argv[2]
csv.field_size_limit(1 << 30)


def rows(name):
    with open(f"{src}/{name}", newline="", encoding="utf-8") as f:
        yield from csv.DictReader(f)


def writer(name, header):
    f = open(f"{dst}/{name}.csv", "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    return f, w


emails = {}
fa, wa = writer("auth_user", ["id", "email", "password"])
fp, wp = writer("profiles", ["id", "user_id", "name"])
for r in rows("users.csv"):
    email = r["email"].strip().lower()
    emails[r["id"]] = email
    wa.writerow([r["id"], email, r["password"]])
    wp.writerow([r["id"], r["id"], r["name"].strip()])
fa.close()
fp.close()

# Notes d'abord : le compteur de chaque carnet.
note_count = Counter()
note_info = {}
fn, wn = writer("notes", ["id", "notebook_id", "author_id", "title", "body", "search", "version",
                          "pinned", "remind_on", "created_at", "updated_at"])
fv, wv = writer("note_versions", ["id", "note_id", "version", "title", "body", "author_id", "created_at"])
for r in rows("notes.csv"):
    title, body = r["title"], r["body"]
    note_count[r["notebook_id"]] += 1
    note_info[r["id"]] = (r["notebook_id"], r["pinned"], r["updated_at"])
    wn.writerow([r["id"], r["notebook_id"], r["author_id"], title, body,
                 (title + " " + body).lower(), 1, r["pinned"], r["remind_on"],
                 r["created_at"], r["updated_at"]])
    wv.writerow([r["id"], r["id"], 1, title, body, r["author_id"], r["updated_at"]])
fn.close()
fv.close()

fb, wb = writer("notebooks", ["id", "name", "note_count", "created_at"])
for r in rows("notebooks.csv"):
    wb.writerow([r["id"], r["name"], note_count[r["id"]], r["created_at"]])
fb.close()

fm, wm = writer("members", ["id", "notebook_id", "user_id", "role", "rank", "email"])
for i, r in enumerate(rows("members.csv"), 1):
    wm.writerow([i, r["notebook_id"], r["user_id"], r["role"],
                 0 if r["role"] == "owner" else 1, emails[r["user_id"]]])
fm.close()

kw_count = Counter()
fk, wk = writer("note_keywords", ["id", "note_id", "notebook_id", "word", "pinned", "updated_at"])
for i, r in enumerate(rows("note_keywords.csv"), 1):
    nb, pinned, updated = note_info[r["note_id"]]
    kw_count[(nb, r["word"])] += 1
    wk.writerow([i, r["note_id"], nb, r["word"], pinned, updated])
fk.close()

fc, wc = writer("notebook_keywords", ["id", "notebook_id", "word", "note_count"])
for i, ((nb, word), n) in enumerate(sorted(kw_count.items()), 1):
    wc.writerow([i, nb, word, n])
fc.close()
