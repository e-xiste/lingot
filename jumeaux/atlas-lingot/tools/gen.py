#!/usr/bin/env python3
"""Jeu d'essai d'après l'annexe C : gen.py <dossier> <nb_villes> [nb_villes_du_gros_pays]"""
import csv, os, random, sys
out, n = sys.argv[1], int(sys.argv[2]); big = int(sys.argv[3]) if len(sys.argv) > 3 else 0
random.seed(42)
os.makedirs(out, exist_ok=True)
L = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'
specials = {'FR': 'France', 'DE': 'Allemagne', 'CI': "Côte d'Ivoire", 'ES': 'Espagne', 'US': 'États-Unis',
            'BA': 'Bosnie, Herzégovine', 'XX': '<b>Pays</b> "test"', 'AX': 'Åland', 'ZZ': 'Zoé', 'EM': 'Pays vide'}
codes = list(specials)
while len(codes) < 249:
    c = random.choice(L) + random.choice(L)
    if c not in codes: codes.append(c)
syl = ['ka', 'lo', 'ma', 'ri', 'san', 'to', 'vel', 'é', 'or', 'an', 'qu', 'ber', 'li', 'mo', 'ña', 'zü', 'tha', 'po', 'gra', 'nd']
with open(os.path.join(out, 'countries.csv'), 'w', newline='', encoding='utf-8') as f:
    w = csv.writer(f); w.writerow(['code', 'name', 'region', 'population', 'area'])
    for c in codes:
        name = specials.get(c) or (''.join(random.choice(syl) for _ in range(3)).capitalize() + ' ' + c)
        w.writerow([c, name, random.choice(['Europe', 'Asie', 'Afrique', 'Amériques', 'Océanie']),
                    random.randint(1000, 1400000000), random.randint(1, 17000000)])
fixed = ['Paris', 'Lyon', 'Saint-Étienne', 'Évry', 'Zürich', 'São Paulo', 'Washington, D.C.',
         '<script>alert(1)</script>', 'Ville "citée"', 'Ålesund', 'İstanbul', 'Œuf', 'paris', 'Lyon']
pool = [c for c in codes if c != 'EM']
with open(os.path.join(out, 'cities.csv'), 'w', newline='', encoding='utf-8') as f:
    w = csv.writer(f); w.writerow(['id', 'country', 'name', 'population', 'lat', 'lon'])
    for i, cid in enumerate(random.sample(range(1, n * 3), n)):
        c = 'FR' if i < big else random.choice(pool)
        if i < len(fixed): name = fixed[i]
        elif i % 997 == 0: name = fixed[i % len(fixed)]
        else: name = ''.join(random.choice(syl) for _ in range(random.randint(2, 4))).capitalize()
        pop = random.choice([1000, 5000, 20000]) if i % 7 == 0 else int(random.paretovariate(1.2) * 800)
        w.writerow([cid, c, name, min(pop, 39000000), '%.4f' % random.uniform(-89, 89), '%.4f' % random.uniform(-179, 179)])
