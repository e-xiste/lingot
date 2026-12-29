#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C en un CSV par table de l'application Lingot."""
import csv
import os
import sys

csv.field_size_limit(1 << 30)
src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)


def low(s):
    # Minuscules simples, caractère par caractère (3.1) ; str.lower() suffit hors cas rares.
    t = s.lower()
    if len(t) == len(s) and "Σ" not in s:
        return t
    return "".join(c.lower() if len(c.lower()) == 1 else c for c in s)


def rows(name):
    with open(os.path.join(src, name), newline="", encoding="utf-8") as f:
        r = csv.reader(f)
        next(r)
        yield from r


def writer(name, header):
    f = open(os.path.join(dst, name), "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    return f, w


fa, wa = writer("auth_user.csv", ["id", "email", "password"])
fp, wp = writer("profiles.csv", ["id", "user_id", "name"])
for uid, email, password, name in rows("users.csv"):
    wa.writerow([uid, low(email.strip()), password])
    wp.writerow([uid, uid, name])
fa.close(); fp.close()

fb, wb = writer("notebooks.csv", ["id", "name", "created_at"])
for r in rows("notebooks.csv"):
    wb.writerow(r[:3])
fb.close()

fm, wm = writer("members.csv", ["id", "notebook_id", "user_id", "role"])
for i, (nb, uid, role) in enumerate(rows("members.csv"), 1):
    wm.writerow([i, nb, uid, role])
fm.close()

meta = {}
fn, wn = writer("notes.csv", ["id", "notebook_id", "author_id", "title", "haystack", "version",
                              "cur_vid", "pinned", "remind_on", "created_at", "updated_at"])
fv, wv = writer("versions.csv", ["id", "note_id", "version", "title", "body", "author_id", "created_at"])
for nid, nb, author, title, body, pinned, remind, created, updated in rows("notes.csv"):
    wn.writerow([nid, nb, author, title, low(title) + " " + low(body), 1, nid, pinned, remind, created, updated])
    wv.writerow([nid, nid, 1, title, body, author, updated])
    meta[nid] = (nb, pinned, updated)
fn.close(); fv.close()

kw = {}
fk, wk = writer("note_keywords.csv", ["id", "note_id", "keyword_id", "pinned", "updated_at"])
for i, (nid, word) in enumerate(rows("note_keywords.csv"), 1):
    nb, pinned, updated = meta[nid]
    key = (nb, word)
    kid = kw.get(key)
    if kid is None:
        kid = kw[key] = len(kw) + 1
    wk.writerow([i, nid, kid, pinned, updated])
fk.close()

fw, ww = writer("keywords.csv", ["id", "notebook_id", "word"])
for (nb, word), kid in kw.items():
    ww.writerow([kid, nb, word])
fw.close()
