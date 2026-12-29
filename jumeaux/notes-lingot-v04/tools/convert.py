#!/usr/bin/env python3
"""Annexe C -> un CSV par table Lingot (lingot import --dir).

users.csv      -> auth_user.csv (id,email,password) + profiles.csv
notebooks.csv  -> notebooks.csv
members.csv    -> members.csv (id attribué)
notes.csv      -> notes.csv (version 1) + note_versions.csv (version 1, instant updated_at)
note_keywords  -> keywords.csv (mots distincts par carnet) + note_keywords.csv
"""
import csv
import os
import sys

csv.field_size_limit(1 << 30)
src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)


def rd(name):
    f = open(os.path.join(src, name), newline="", encoding="utf-8")
    r = csv.reader(f)
    header = next(r)
    return header, r


def wr(name, header):
    f = open(os.path.join(dst, name), "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    return f, w


# Comptes et profils
h, r = rd("users.csv")
ix = {k: i for i, k in enumerate(h)}
fa, wa = wr("auth_user.csv", ["id", "email", "password"])
fp, wp = wr("profiles.csv", ["id", "user_id", "name"])
for row in r:
    uid = row[ix["id"]]
    wa.writerow([uid, row[ix["email"]].lower(), row[ix["password"]]])
    wp.writerow([uid, uid, row[ix["name"]]])
fa.close(); fp.close()

# Carnets
h, r = rd("notebooks.csv")
ix = {k: i for i, k in enumerate(h)}
f, w = wr("notebooks.csv", ["id", "name", "created_at"])
for row in r:
    w.writerow([row[ix["id"]], row[ix["name"]], row[ix["created_at"]]])
f.close()

# Membres
h, r = rd("members.csv")
ix = {k: i for i, k in enumerate(h)}
f, w = wr("members.csv", ["id", "notebook_id", "user_id", "role"])
for n, row in enumerate(r, 1):
    w.writerow([n, row[ix["notebook_id"]], row[ix["user_id"]], row[ix["role"]]])
f.close()

# Notes et leur version 1
h, r = rd("notes.csv")
ix = {k: i for i, k in enumerate(h)}
fn, wn = wr("notes.csv", ["id", "notebook_id", "author_id", "title", "body", "version",
                          "pinned", "remind_on", "created_at", "updated_at"])
fv, wv = wr("note_versions.csv", ["id", "note_id", "version", "title", "body",
                                  "author_id", "created_at"])
meta = {}
i_id, i_nb, i_au, i_t, i_b = ix["id"], ix["notebook_id"], ix["author_id"], ix["title"], ix["body"]
i_p, i_r, i_c, i_u = ix["pinned"], ix["remind_on"], ix["created_at"], ix["updated_at"]
for row in r:
    nid = row[i_id]
    pinned = "true" if row[i_p].strip().lower() == "true" else "false"
    wn.writerow([nid, row[i_nb], row[i_au], row[i_t], row[i_b], 1, pinned,
                 row[i_r], row[i_c], row[i_u]])
    wv.writerow([nid, nid, 1, row[i_t], row[i_b], row[i_au], row[i_u]])
    meta[int(nid)] = (int(row[i_nb]), pinned, row[i_u])
fn.close(); fv.close()

# Mots-clés
h, r = rd("note_keywords.csv")
ix = {k: i for i, k in enumerate(h)}
fk, wk = wr("keywords.csv", ["id", "notebook_id", "word"])
fl, wl = wr("note_keywords.csv", ["id", "note_id", "keyword_id", "pinned", "updated_at"])
kid = {}
i_n, i_w = ix["note_id"], ix["word"]
# Triées par note : l'id de chaque ligne suit l'id de la note, et la page filtrée
# par mot-clé (triée par épingle, dernière modification, puis id de la ligne)
# départage les égalités dans l'ordre des notes, comme le cahier le veut.
pairs = sorted(((int(row[i_n]), row[i_w]) for row in r))
for n, (note_id, word) in enumerate(pairs, 1):
    nb, pinned, upd = meta[note_id]
    key = (nb, word)
    k = kid.get(key)
    if k is None:
        k = len(kid) + 1
        kid[key] = k
        wk.writerow([k, nb, word])
    wl.writerow([n, note_id, k, pinned, upd])
fk.close(); fl.close()
