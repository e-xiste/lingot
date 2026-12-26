#!/usr/bin/env python3
"""Fabrique un jeu d'essai au format de l'annexe C : gen.py <dossier> <villes> [villes_du_grand_pays]."""
import csv, os, random, sys

out, n = sys.argv[1], int(sys.argv[2])
big = int(sys.argv[3]) if len(sys.argv) > 3 else n // 5
random.seed(42)
os.makedirs(out, exist_ok=True)
regions = ["Europe", "Asia", "Africa", "Americas", "Oceania"]
letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
codes = []
for a in letters:
    for b in letters:
        codes.append(a + b)
random.shuffle(codes)
codes = sorted(codes[:249])
special = {"FR": "France", "DE": "Allemagne", "CI": "Côte d'Ivoire", "KR": "Corée, République de",
           "XS": "<b>Pays</b> \"balisé\"", "ZA": "Afrique du Sud", "AE": "Émirats arabes unis"}
for c in special:
    if c not in codes:
        codes[random.randrange(len(codes))] = c
codes = sorted(set(codes))
while len(codes) < 249:
    c = random.choice(letters) + random.choice(letters)
    if c not in codes:
        codes.append(c)
codes = sorted(codes)
names = {}
with open(os.path.join(out, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["code", "name", "region", "population", "area"])
    for i, c in enumerate(codes):
        name = special.get(c, "Pays " + c + random.choice(["", "ie", "ania", "istan", "land"]))
        names[c] = name
        pop = random.choice([1000000, 1000000, random.randint(1000, 1400000000)])
        w.writerow([c, name, random.choice(regions), pop, random.randint(1, 17000000)])
syll = ["la", "ri", "bo", "ma", "zé", "ün", "ço", "ka", "to", "ville", "san", "é", "ar", "on", "lyon", "par", "is"]
bigc = "CN" if "CN" in codes else codes[40]
with open(os.path.join(out, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "country", "name", "population", "lat", "lon"])
    ids = random.sample(range(1, n * 3), n)
    for k, i in enumerate(ids):
        if k < big:
            c = bigc
        else:
            c = random.choice(codes)
        r = random.random()
        if k % 997 == 0:
            name = "Lyon"
        elif k % 1009 == 0:
            name = "Saint-Denis, La Réunion"
        elif k % 1013 == 0:
            name = "<i>Ville</i> \"citée\" & co"
        elif k % 1019 == 0:
            name = "Éragny"
        else:
            name = "".join(random.choice(syll) for _ in range(random.randint(2, 4))).capitalize()
        pop = random.choice([1000, 5000, 10000, random.randint(0, 25000000 if r < 0.001 else 300000)])
        w.writerow([i, c, name, pop, round(random.uniform(-90, 90), 4), round(random.uniform(-180, 180), random.choice([2, 3, 4, 5]))])
print("big country", bigc)
