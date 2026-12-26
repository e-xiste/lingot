#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C en un CSV par table de l'application
(`lingot import` charge `<table>.csv`). Calcule ce que l'application tient
d'ordinaire à l'écriture : compteurs de notes, de mots-clés, version 1,
copies de l'épingle et de la date dans note_keywords, email et nom des
membres. Usage : prepare_import.py <dossier source> <dossier cible>"""
import csv
import os
import sys

csv.field_size_limit(1 << 30)
src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)


def rows(name):
    with open(os.path.join(src, name), newline="", encoding="utf-8") as f:
        r = csv.reader(f)
        head = next(r)
        idx = {h: i for i, h in enumerate(head)}
        for row in r:
            if row:
                yield idx, row


def writer(name, head):
    f = open(os.path.join(dst, name), "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(head)
    return f, w


# Comptes et profils.
emails, names = {}, {}
fa, wa = writer("auth_user.csv", ["id", "email", "password"])
fp, wp = writer("profiles.csv", ["id", "user_id", "name"])
for idx, r in rows("users.csv"):
    uid = r[idx["id"]]
    email = r[idx["email"]].lower()
    emails[uid] = email
    names[uid] = r[idx["name"]]
    wa.writerow([uid, email, r[idx["password"]]])
    wp.writerow([uid, uid, r[idx["name"]]])
fa.close()
fp.close()

# Notes : index compact pour les mots-clés, compteur par carnet.
note_count = {}
note_info = {}
fn, wn = writer("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "pinned",
                              "remind_on", "version", "created_at", "updated_at"])
fv, wv = writer("note_versions.csv", ["id", "note_id", "version", "author_id", "created_at"])
for idx, r in rows("notes.csv"):
    nid, nb = r[idx["id"]], r[idx["notebook_id"]]
    pinned = r[idx["pinned"]].strip().lower()
    upd = r[idx["updated_at"]]
    author = r[idx["author_id"]]
    wn.writerow([nid, nb, author, r[idx["title"]], r[idx["body"]], pinned,
                 r[idx["remind_on"]], 1, r[idx["created_at"]], upd])
    wv.writerow([nid, nid, 1, author, upd])
    note_count[nb] = note_count.get(nb, 0) + 1
    note_info[int(nid)] = (int(nb), pinned == "true", upd)
fn.close()
fv.close()

fb, wb = writer("notebooks.csv", ["id", "name", "note_count", "created_at"])
for idx, r in rows("notebooks.csv"):
    nb = r[idx["id"]]
    wb.writerow([nb, r[idx["name"]], note_count.get(nb, 0), r[idx["created_at"]]])
fb.close()

fm, wm = writer("members.csv", ["id", "notebook_id", "user_id", "role", "rank", "email", "name"])
for i, (idx, r) in enumerate(rows("members.csv"), 1):
    uid, role = r[idx["user_id"]], r[idx["role"]]
    wm.writerow([i, r[idx["notebook_id"]], uid, role, 0 if role == "owner" else 1,
                 emails[uid], names[uid]])
fm.close()

kw_count = {}
fk, wk = writer("note_keywords.csv", ["id", "note_id", "notebook_id", "word", "pinned", "updated_at"])
for i, (idx, r) in enumerate(rows("note_keywords.csv"), 1):
    nid, word = int(r[idx["note_id"]]), r[idx["word"]]
    nb, pinned, upd = note_info[nid]
    wk.writerow([i, nid, nb, word, "true" if pinned else "false", upd])
    key = (nb, word)
    kw_count[key] = kw_count.get(key, 0) + 1
fk.close()

fc, wc = writer("notebook_keywords.csv", ["id", "notebook_id", "word", "n"])
for i, ((nb, word), n) in enumerate(sorted(kw_count.items()), 1):
    wc.writerow([i, nb, word, n])
fc.close()
