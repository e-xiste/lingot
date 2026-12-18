#!/usr/bin/env python3
"""Fabrique un jeu d'essai au format de l'annexe C : genere.py <dossier> <nombre de villes> [ville du grand pays]."""
import csv, os, random, string, sys

out, n = sys.argv[1], int(sys.argv[2])
big = int(sys.argv[3]) if len(sys.argv) > 3 else n // 5
rnd = random.Random(42)
os.makedirs(out, exist_ok=True)

specials = ["Côte d'Ivoire", "Corée, République de", "Åland", "<b>Gras</b>", 'Le "Pays"', "Émirats", "Zanzibar", "Ägypten", "ÉTATS & Co", "São Tomé"]
codes = sorted({a + b for a in string.ascii_uppercase for b in string.ascii_uppercase})
rnd.shuffle(codes)
codes = sorted(codes[:249])
syll = ["ba", "ri", "lo", "sa", "an", "to", "mé", "ville", "ber", "gu", "é", "ka", "nor", "dí", "es", "ø", "ç", "on", "port", "sur"]
countries = []
for i, c in enumerate(codes):
    name = specials[i] if i < len(specials) else "".join(rnd.choice(syll) for _ in range(rnd.randint(2, 4))).capitalize() + " " + c
    countries.append((c, name, rnd.choice(["Europe", "Asie", "Afrique", "Amériques", "Océanie"]), rnd.randint(10_000, 1_400_000_000), rnd.randint(1, 17_000_000)))
# deux pays à égalité de population
countries[20] = countries[20][:3] + (countries[21][3],) + countries[20][4:]
with open(os.path.join(out, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["code", "name", "region", "population", "area"])
    w.writerows(countries)

pool = ["".join(rnd.choice(syll) for _ in range(rnd.randint(1, 4))).capitalize() for _ in range(max(50, n // 20))]
pool += ["Saint-Étienne", "Lyon, la ville", "<script>alert(1)</script>", 'Quote "Town"', "Évry", "évry", "Zürich", "Ångström", "İstanbul", "Paris", "PARIS", "a"]
bigc = countries[5][0]
others = [c[0] for c in countries if c[0] != bigc]
with open(os.path.join(out, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "country", "name", "population", "lat", "lon"])
    ids = rnd.sample(range(1, n * 3), n)
    for k, cid in enumerate(ids):
        country = bigc if k < big else rnd.choice(others)
        name = pool[k] if k < len(pool) else rnd.choice(pool)
        pop = rnd.choice([1000, 5000, 100000]) if k % 7 == 0 else int(rnd.paretovariate(1.2) * 1000) % 30_000_000
        w.writerow([cid, country, name, pop, round(rnd.uniform(-90, 90), 4), round(rnd.uniform(-180, 180), 4)])
print("pays", len(countries), "villes", n, "grand pays", bigc)
