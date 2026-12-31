#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C en un CSV par table Lingot (lingot import --dir).

Usage : import.py <dossier source> <dossier cible>
"""
import csv
import os
import sys

csv.field_size_limit(1 << 30)
src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)


def rows(name):
    with open(os.path.join(src, name), newline='', encoding='utf-8') as f:
        r = csv.reader(f)
        head = next(r)
        for row in r:
            if row:
                yield dict(zip(head, row))


def writer(name, head):
    f = open(os.path.join(dst, name), 'w', newline='', encoding='utf-8')
    w = csv.writer(f, lineterminator='\n')
    w.writerow(head)
    return f, w


# Comptes : auth_user (adresse en minuscules, mot de passe haché par lingot import) et profils.
fa, wa = writer('auth_user.csv', ['id', 'email', 'password'])
fp, wp = writer('profiles.csv', ['id', 'user_id', 'name'])
for u in rows('users.csv'):
    wa.writerow([u['id'], u['email'].strip().lower(), u['password']])
    wp.writerow([u['id'], u['id'], u['name']])
fa.close(); fp.close()

# Notes : version 1 recopiée dans versions ; compteur par carnet.
note_nb = {}
note_count = {}
fn, wn = writer('notes.csv', ['id', 'notebook_id', 'author_id', 'title', 'body', 'ft', 'version',
                              'pinned', 'remind_on', 'created_at', 'updated_at'])
fv, wv = writer('versions.csv', ['id', 'note_id', 'version', 'title', 'body', 'author_id', 'created_at'])
for n in rows('notes.csv'):
    nid, nb = n['id'], n['notebook_id']
    note_nb[nid] = (nb, n['pinned'], n['updated_at'])
    note_count[nb] = note_count.get(nb, 0) + 1
    title, body = n['title'], n['body']
    wn.writerow([nid, nb, n['author_id'], title, body, (title + ' ' + body).lower(), 1,
                 n['pinned'], n['remind_on'], n['created_at'], n['updated_at']])
    wv.writerow([nid, nid, 1, title, body, n['author_id'], n['updated_at']])
fn.close(); fv.close()

fb, wb = writer('notebooks.csv', ['id', 'name', 'note_count', 'created_at'])
for b in rows('notebooks.csv'):
    wb.writerow([b['id'], b['name'], note_count.get(b['id'], 0), b['created_at']])
fb.close()

fm, wm = writer('members.csv', ['id', 'notebook_id', 'user_id', 'role'])
for i, m in enumerate(rows('members.csv'), 1):
    wm.writerow([i, m['notebook_id'], m['user_id'], m['role']])
fm.close()

# Mots-clés : liens note → mot, et mots par carnet avec leur nombre de notes.
kw = {}
fk, wk = writer('note_keywords.csv', ['id', 'note_id', 'notebook_id', 'word', 'pinned', 'updated_at'])
for i, k in enumerate(rows('note_keywords.csv'), 1):
    word = k['word'].lower()
    nb, pinned, updated = note_nb[k['note_id']]
    wk.writerow([i, k['note_id'], nb, word, pinned, updated])
    key = (nb, word)
    kw[key] = kw.get(key, 0) + 1
fk.close()
fw, ww = writer('keywords.csv', ['id', 'notebook_id', 'word', 'note_count'])
for i, ((nb, word), c) in enumerate(sorted(kw.items(), key=lambda x: (int(x[0][0]), x[0][1])), 1):
    ww.writerow([i, nb, word, c])
fw.close()
