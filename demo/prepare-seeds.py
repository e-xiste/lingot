#!/usr/bin/env python3
"""Prépare les jeux de démonstration dans demo/seed/<app>/ (non versionné).

Les comptes de démonstration affichés sur le site (DEMO) prennent le mot de passe
public DEMO_PASSWORD ; tous les autres comptes du jeu reçoivent un mot de passe
aléatoire, jeté aussitôt. Tout est remis à zéro chaque nuit.

Usage, depuis la racine du dépôt :
    python3 -I demo/prepare-seeds.py <jeu Réservations>   # par exemple acceptance-reservations/data/petit
"""
import csv, os, re, secrets, shutil, struct, subprocess, sys, tempfile, zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEED = os.path.join(ROOT, 'demo', 'seed')


DEMO_PASSWORD = 'demo-lingot'
DEMO = {
    'admin01@example.test', 'staff01@example.test', 'client001@example.test',  # Réservations
    'star@example.test', 'user2@example.test',  # Fil
    'alice@example.test', 'bob@example.test',  # Notes
}


def scramble(path):
    """Colonne password de auth_user.csv : DEMO_PASSWORD pour les comptes DEMO, aléatoire sinon."""
    with open(path, newline='') as f:
        rows = list(csv.DictReader(f))
        cols = list(rows[0].keys()) if rows else ['id', 'email', 'password']
    for r in rows:
        r['password'] = DEMO_PASSWORD if r['email'].lower() in DEMO else secrets.token_urlsafe(18)
    with open(path, 'w', newline='') as f:
        w = csv.DictWriter(f, fieldnames=cols)
        w.writeheader()
        w.writerows(rows)
    return len(rows)


def fresh(name):
    d = os.path.join(SEED, name)
    if os.path.isdir(d):
        shutil.rmtree(d)
    os.makedirs(d)
    return d


def reservations(src):
    """Même découpage que reference/reservations/run.sh : users.csv donne auth_user et profiles."""
    out = fresh('reservations')
    line = re.compile(r'^([0-9]+),(.*),([^,]*),([^,]*),([^,]*)$')
    with open(os.path.join(src, 'users.csv')) as f:
        lines = f.read().splitlines()[1:]
    with open(os.path.join(out, 'auth_user.csv'), 'w') as a, open(os.path.join(out, 'profiles.csv'), 'w') as p:
        a.write('id,email,password\n')
        p.write('id,user_id,name,role\n')
        for l in lines:
            m = line.match(l)
            if not m:
                sys.exit(f'ligne illisible dans users.csv : {l[:40]}')
            i, name, email, pw, role = m.groups()
            a.write(f'{i},{email},{pw}\n')
            p.write(f'{i},{i},{name},{role}\n')
    for n in ('services.csv', 'codes.csv', 'bookings.csv'):
        shutil.copy(os.path.join(src, n), out)
    return scramble(os.path.join(out, 'auth_user.csv'))


def reservations_symfony():
    """Le même jeu pour la jumelle Symfony : users.csv recomposé depuis auth_user et profiles."""
    src, out = os.path.join(SEED, 'reservations'), fresh('reservations-symfony')
    with open(os.path.join(src, 'auth_user.csv'), newline='') as f:
        auth = {r['id']: r for r in csv.DictReader(f)}
    with open(os.path.join(src, 'profiles.csv'), newline='') as f, \
            open(os.path.join(out, 'users.csv'), 'w', newline='') as g:
        w = csv.writer(g, lineterminator='\n')
        w.writerow(['id', 'name', 'email', 'password', 'role'])
        for r in csv.DictReader(f):
            a = auth[r['user_id']]
            w.writerow([a['id'], r['name'], a['email'], a['password'], r['role']])
    for n in ('services.csv', 'codes.csv', 'bookings.csv'):
        shutil.copy(os.path.join(src, n), out)
    return len(auth)


def png(width, height, pixel):
    """Une image PNG en couleurs vraies, sans bibliothèque : pixel(x, y) -> (r, g, b)."""
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    raw = b''.join(b'\0' + bytes(c for x in range(width) for c in pixel(x, y)) for y in range(height))
    head = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', head) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')


PALETTE = [(0xE0, 0x6C, 0x4F), (0x3D, 0x8B, 0xC9), (0x5B, 0xA8, 0x6B), (0xE8, 0xB9, 0x3C),
           (0x8E, 0x6C, 0xC4), (0x2F, 0x9E, 0x9A), (0xD9, 0x5D, 0x8C), (0x55, 0x60, 0x70)]


def motif(n, size):
    """Motif n : disque, damier, bandes, dégradé, anneaux ; deux couleurs de PALETTE."""
    a, b = PALETTE[n % len(PALETTE)], PALETTE[(n * 3 + 1) % len(PALETTE)]
    c = size / 2
    kind = n % 5
    def pixel(x, y):
        if kind == 0:
            on = (x - c) ** 2 + (y - c) ** 2 < (size * 0.32) ** 2
        elif kind == 1:
            on = (x // (size // 6) + y // (size // 6)) % 2 == 0
        elif kind == 2:
            on = ((x + y) // (size // 8)) % 2 == 0
        elif kind == 3:
            t = x / size
            return tuple(int(a[i] * (1 - t) + b[i] * t) for i in range(3))
        else:
            on = int(((x - c) ** 2 + (y - c) ** 2) ** 0.5 // (size // 10)) % 2 == 0
        return a if on else b
    return png(size, size, pixel)


def add_files(out, table, col, folder, pick, size):
    """Ajoute la colonne `file` col à table.csv : une image sous files/<folder>/ pour les lignes choisies."""
    path = os.path.join(out, table + '.csv')
    with open(path, newline='') as f:
        rows = list(csv.DictReader(f))
    cols = list(rows[0].keys()) + [col]
    os.makedirs(os.path.join(out, 'files', folder), exist_ok=True)
    n = 0
    for i, r in enumerate(rows):
        r[col] = ''
        if pick(i, r):
            name = f'{folder}/{table}-{r["id"]}.png'
            with open(os.path.join(out, 'files', name), 'wb') as f:
                f.write(motif(n, size))
            r[col] = 'files/' + name
            n += 1
    with open(path, 'w', newline='') as f:
        w = csv.DictWriter(f, fieldnames=cols)
        w.writeheader()
        w.writerows(rows)
    return n


def fil():
    """Avatars et photos : de petites images PNG à motifs (disques, damiers, bandes), écrites
    sous files/ et nommées par les colonnes `file` des CSV, que `lingot import` charge
    (docs/02-langage-v0.md, « Import et export des fichiers »)."""
    out = fresh('fil')
    tools = os.path.join(ROOT, 'demo', 'fil', 'tools')
    with tempfile.TemporaryDirectory() as raw:
        # 200 abonnés de la star : chaque démarrage hache tous les mots de passe du jeu.
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'gen_test.py'), raw, '200'], check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'convert.py'), raw, out], check=True,
                       stdout=subprocess.DEVNULL)
    # Un avatar pour un profil sur trois (les deux comptes de démonstration compris),
    # une photo pour un message sur onze.
    avatars = add_files(out, 'profiles', 'avatar', 'avatars', lambda i, r: i % 3 == 0 or i < 2, 96)
    photos = add_files(out, 'posts', 'photo', 'photos', lambda i, r: i % 11 == 0, 240)
    print(f'fil : {avatars} avatars, {photos} photos')
    return scramble(os.path.join(out, 'auth_user.csv'))


def fil_symfony():
    """Le même jeu pour la jumelle Symfony du Fil, aux colonnes de l'annexe C de
    docs/11-fil-cahier-des-charges.md : sans images, compteurs ni fil précalculé."""
    src, out = os.path.join(SEED, 'fil'), fresh('fil-symfony')
    def rows(name):
        with open(os.path.join(src, name + '.csv'), newline='') as f:
            return list(csv.DictReader(f))
    def write(name, cols, data):
        with open(os.path.join(out, name + '.csv'), 'w', newline='') as f:
            w = csv.writer(f, lineterminator='\n')
            w.writerow(cols)
            w.writerows([r[c] for c in cols] for r in data)
    auth = {r['id']: r for r in rows('auth_user')}
    users = [dict(auth[p['user_id']], handle=p['handle'], name=p['name']) for p in rows('profiles')]
    write('users', ['id', 'email', 'password', 'handle', 'name'], sorted(users, key=lambda r: int(r['id'])))
    write('posts', ['id', 'author_id', 'reply_to', 'body', 'created_at'], rows('posts'))
    write('follows', ['follower_id', 'followee_id', 'created_at'], rows('follows'))
    write('likes', ['user_id', 'post_id', 'created_at'], rows('likes'))
    return len(users)


def notes():
    """Deux comptes qui partagent un carnet, et un carnet personnel."""
    out = fresh('notes')
    t = '2026-12-01T09:00:00Z'
    files = {
        'auth_user': (['id', 'email', 'password'], [(1, 'alice@example.test', ''), (2, 'bob@example.test', '')]),
        'notebooks': (['id', 'name', 'created_at'], [(1, 'Projet commun', t), (2, 'Carnet d\'Alice', t)]),
        'members': (['id', 'notebook_id', 'user_id', 'role'],
                    [(1, 1, 1, 'owner'), (2, 1, 2, 'editor'), (3, 2, 1, 'owner')]),
        'notes': (['id', 'notebook_id', 'title', 'body', 'pinned', 'remind_on', 'created_at'], [
            (1, 1, 'Ordre du jour', 'Point d\'avancement, démos, questions.', 'true', '2026-12-15', t),
            (2, 1, 'Idées', 'Écrire une application en Lingot avec un agent.', 'false', '', t),
            (3, 2, 'Courses', 'Pain, café, chocolat.', 'false', '', t),
        ]),
        'keywords': (['id', 'notebook_id', 'word'], [(1, 1, 'réunion'), (2, 1, 'idée')]),
        'note_keywords': (['id', 'note_id', 'keyword_id'], [(1, 1, 1), (2, 2, 2)]),
    }
    for name, (cols, rows) in files.items():
        with open(os.path.join(out, name + '.csv'), 'w', newline='') as f:
            w = csv.writer(f)
            w.writerow(cols)
            w.writerows(rows)
    return scramble(os.path.join(out, 'auth_user.csv'))


def notes_symfony():
    """Le même jeu pour la jumelle Symfony de Notes, aux colonnes de l'annexe C de
    docs/12-notes-cahier-des-charges.md : auteur et date de modification ajoutés, mots-clés par mot."""
    src, out = os.path.join(SEED, 'notes'), fresh('notes-symfony')
    def rows(name):
        with open(os.path.join(src, name + '.csv'), newline='') as f:
            return list(csv.DictReader(f))
    def write(name, cols, data):
        with open(os.path.join(out, name + '.csv'), 'w', newline='') as f:
            w = csv.writer(f, lineterminator='\n')
            w.writerow(cols)
            w.writerows(data)
    users = rows('auth_user')
    write('users', ['id', 'email', 'password', 'name'],
          [(u['id'], u['email'], u['password'], u['email'].split('@')[0].capitalize()) for u in users])
    write('notebooks', ['id', 'name', 'created_at'], [(b['id'], b['name'], b['created_at']) for b in rows('notebooks')])
    members = rows('members')
    write('members', ['notebook_id', 'user_id', 'role'], [(m['notebook_id'], m['user_id'], m['role']) for m in members])
    owner = {m['notebook_id']: m['user_id'] for m in members if m['role'] == 'owner'}
    write('notes', ['id', 'notebook_id', 'author_id', 'title', 'body', 'pinned', 'remind_on', 'created_at', 'updated_at'],
          [(n['id'], n['notebook_id'], owner[n['notebook_id']], n['title'], n['body'], n['pinned'], n['remind_on'],
            n['created_at'], n['created_at']) for n in rows('notes')])
    words = {k['id']: k['word'] for k in rows('keywords')}
    write('note_keywords', ['note_id', 'word'], [(k['note_id'], words[k['keyword_id']]) for k in rows('note_keywords')])
    return len(users)


def atlas():
    """Atlas : le grand jeu de la suite au vingtième (50 000 villes, mêmes cas nommés), généré par
    acceptance-atlas/tools/gen-data ; atlas-symfony reçoit les CSV de l'annexe C tels quels, atlas
    (livraison Lingot) les CSV préparés par son tools/prep.py."""
    raw = fresh('atlas-symfony')
    subprocess.run(['node', os.path.join(ROOT, 'acceptance-atlas', 'tools', 'gen-data'), '--out', raw,
                    '--reduction', '20'], check=True, stdout=subprocess.DEVNULL)
    cas = raw.rstrip('/') + '.cas.json'
    if os.path.exists(cas):
        os.remove(cas)
    out = fresh('atlas')
    subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'jumeaux', 'atlas-lingot', 'tools', 'prep.py'), raw, out],
                   check=True, stdout=subprocess.DEVNULL)
    with open(os.path.join(raw, 'cities.csv'), encoding='utf-8') as f:
        return sum(1 for _ in f) - 1


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print('reservations :', reservations(sys.argv[1]), 'comptes')
    print('reservations-symfony :', reservations_symfony(), 'comptes')
    print('fil :', fil(), 'comptes')
    print('fil-symfony :', fil_symfony(), 'comptes')
    print('notes :', notes(), 'comptes')
    print('notes-symfony :', notes_symfony(), 'comptes')
    print('atlas :', atlas(), 'villes')
