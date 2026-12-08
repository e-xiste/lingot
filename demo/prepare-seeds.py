#!/usr/bin/env python3
"""Prépare les jeux de démonstration dans demo/seed/<app>/ (non versionné).

Les comptes de démonstration affichés sur le site (DEMO) prennent le mot de passe
public DEMO_PASSWORD ; tous les autres comptes du jeu reçoivent un mot de passe
aléatoire, jeté aussitôt. Tout est remis à zéro chaque nuit.

Usage, depuis la racine du dépôt :
    python3 -I demo/prepare-seeds.py <jeu Réservations>   # par exemple acceptance-reservations/data/petit
"""
import csv, os, re, secrets, shutil, subprocess, sys, tempfile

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


def fil():
    """Sans image : `lingot import` ne charge pas de colonne `file` (docs/02-langage-v0.md,
    « Fichiers téléversés », Hors périmètre). Avatars et photos restent vides au départ ;
    on les envoie par les formulaires de l'application (réglages, publication)."""
    out = fresh('fil')
    tools = os.path.join(ROOT, 'demo', 'fil', 'tools')
    with tempfile.TemporaryDirectory() as raw:
        # 200 abonnés de la star : chaque démarrage hache tous les mots de passe du jeu.
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'gen_test.py'), raw, '200'], check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'convert.py'), raw, out], check=True,
                       stdout=subprocess.DEVNULL)
    return scramble(os.path.join(out, 'auth_user.csv'))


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


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print('reservations :', reservations(sys.argv[1]), 'comptes')
    print('fil :', fil(), 'comptes')
    print('notes :', notes(), 'comptes')
