#!/usr/bin/env python3
"""Prépare les CSV de l'annexe C pour `lingot import` : prep.py <entrée> <sortie>.

Les villes et les pays ne changent jamais : les chiffres dérivés (rang dans le pays,
part de la population urbaine, nombre de villes, somme urbaine, plus grande ville,
total) sont calculés ici une fois, au lieu d'un comptage à chaque page vue.
"""
import csv, json, os, sys
from decimal import Decimal, ROUND_HALF_UP

src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)
csv.field_size_limit(1 << 24)


def num(text):
    """Coordonnée en nombre JSON (colonne `json`, rendue telle quelle par l'API)."""
    t = text.strip()
    try:
        v = json.loads(t)
        if isinstance(v, (int, float)) and not isinstance(v, bool):
            return t
    except ValueError:
        pass
    return json.dumps(float(t))


with open(os.path.join(src, "countries.csv"), newline="", encoding="utf-8-sig") as f:
    countries = list(csv.DictReader(f))
with open(os.path.join(src, "cities.csv"), newline="", encoding="utf-8-sig") as f:
    cities = [(int(r["id"]), r["country"], r["name"], int(r["population"]), num(r["lat"]), num(r["lon"]))
              for r in csv.DictReader(f)]

# Positions dans chacun des quatre tris (population décroissante, croissante, nom
# croissant, décroissant ; identifiant croissant à égalité), dans le monde (g_*) et
# dans le pays (c_*) : une page N sans filtre de nom se lit par un intervalle d'index,
# sans sauter les (N - 1) × taille lignes qui la précèdent.
def orders(rows):
    by_id = sorted(rows, key=lambda c: c[0])
    nd = sorted(by_id, key=lambda c: c[2].encode(), reverse=True)
    return {
        "pd": sorted(rows, key=lambda c: (-c[3], c[0])),
        "pa": sorted(rows, key=lambda c: (c[3], c[0])),
        "na": sorted(rows, key=lambda c: (c[2].encode(), c[0])),
        "nd": nd,
    }

pos = {}
glob = orders(cities)
for k, seq in glob.items():
    for i, c in enumerate(seq, 1):
        pos[("g_" + k, c[0])] = i

by_country = {}
for c in cities:
    by_country.setdefault(c[1], []).append(c)
rank, share = {}, {}
stats = {}
for code, rows in by_country.items():
    for k, seq in orders(rows).items():
        for i, c in enumerate(seq, 1):
            pos[("c_" + k, c[0])] = i
    rows.sort(key=lambda c: (-c[3], c[0]))
    total = sum(c[3] for c in rows)
    stats[code] = (len(rows), total, rows[0][3] if rows else 0)
    for i, c in enumerate(rows):
        rank[c[0]] = i + 1
        if total > 0:
            share[c[0]] = (Decimal(c[3] * 100) / Decimal(total)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        else:
            share[c[0]] = Decimal("0.00")

with open(os.path.join(dst, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "code", "name", "region", "population", "area", "city_count", "urban", "max_city"])
    for i, r in enumerate(countries, 1):
        n, total, top = stats.get(r["code"], (0, 0, 0))
        w.writerow([i, r["code"], r["name"], r["region"], r["population"], r["area"], n, total, top])

POS = ["g_pd", "g_pa", "g_na", "g_nd", "c_pa", "c_na", "c_nd"]  # c_pd est `rank`
with open(os.path.join(dst, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "country", "name", "population", "lat", "lon", "rank", "share", "name_lc", "lat_fr", "lon_fr"] + list(POS))
    for c in cities:
        w.writerow([c[0], c[1], c[2], c[3], c[4], c[5], rank[c[0]], share[c[0]], c[2].lower(), c[4].replace('.', ','), c[5].replace('.', ',')] + [pos[(k, c[0])] for k in POS])

with open(os.path.join(dst, "totals.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "cities", "world"])
    w.writerow([1, len(cities), 1])

# API : un ordre par tri (k), lu par l'index (k, pos) ; la vue choisit k par la ligne de `sorts`.
SORT_KEYS = {"-population": "pd", "population": "pa", "name": "na", "-name": "nd"}
with open(os.path.join(dst, "sorts.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "k", "world"])
    for i, k in enumerate(SORT_KEYS, 1):
        w.writerow([i, k, 1])
with open(os.path.join(dst, "orderings.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "k", "pos", "city_id"])
    n = 0
    for k, short in SORT_KEYS.items():
        for i, c in enumerate(glob[short], 1):
            n += 1
            w.writerow([n, k, i, c[0]])
