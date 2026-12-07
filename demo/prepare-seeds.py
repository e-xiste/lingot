#!/usr/bin/env python3
"""Prépare les jeux de démonstration dans demo/seed/<app>/ (non versionné).

Chaque compte préchargé reçoit un mot de passe aléatoire, jeté aussitôt : personne
ne peut se connecter avec un compte du jeu ; un visiteur crée le sien.

Usage, depuis la racine du dépôt :
    python3 -I demo/prepare-seeds.py <jeu Réservations>   # par exemple acceptance-reservations/data/petit
"""
import csv, os, re, secrets, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEED = os.path.join(ROOT, 'demo', 'seed')


def scramble(path):
    """Remplace la colonne password de auth_user.csv par des valeurs aléatoires."""
    with open(path, newline='') as f:
        rows = list(csv.DictReader(f))
        cols = list(rows[0].keys()) if rows else ['id', 'email', 'password']
    for r in rows:
        r['password'] = secrets.token_urlsafe(18)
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
    out = fresh('fil')
    tools = os.path.join(ROOT, 'demo', 'fil', 'tools')
    with tempfile.TemporaryDirectory() as raw:
        # 200 abonnés de la star : chaque démarrage hache tous les mots de passe du jeu.
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'gen_test.py'), raw, '200'], check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run([sys.executable, '-I', os.path.join(tools, 'convert.py'), raw, out], check=True,
                       stdout=subprocess.DEVNULL)
    return scramble(os.path.join(out, 'auth_user.csv'))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print('reservations :', reservations(sys.argv[1]), 'comptes')
    print('fil :', fil(), 'comptes')
