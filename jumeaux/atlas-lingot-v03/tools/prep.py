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

by_country = {}
for c in cities:
    by_country.setdefault(c[1], []).append(c)
rank, share = {}, {}
stats = {}
for code, rows in by_country.items():
    rows.sort(key=lambda c: (-c[3], c[0]))
    total = sum(c[3] for c in rows)
    stats[code] = (len(rows), total, rows[0][3] if rows else 0)
    for i, c in enumerate(rows):
        rank[c[0]] = i + 1
        if total > 0:
            share[c[0]] = (Decimal(c[3] * 100) / Decimal(total)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        else:
            share[c[0]] = Decimal("0.00")

# Villes parmi les 10 000 premières d'un des quatre tris : l'export sans filtre ne lit qu'elles.
top_ids = set()
for key in (lambda c: (c[2].encode(), c[0]), lambda c: (c[3], c[0]), lambda c: (-c[3], c[0])):
    top_ids.update(c[0] for c in sorted(cities, key=key)[:10000])
by_id = sorted(cities, key=lambda c: c[0])
by_name_desc = sorted(by_id, key=lambda c: c[2].encode(), reverse=True)
top_ids.update(c[0] for c in by_name_desc[:10000])

with open(os.path.join(dst, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "code", "name", "region", "population", "area", "city_count", "urban", "max_city"])
    for i, r in enumerate(countries, 1):
        n, total, top = stats.get(r["code"], (0, 0, 0))
        w.writerow([i, r["code"], r["name"], r["region"], r["population"], r["area"], n, total, top])

with open(os.path.join(dst, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "country", "name", "population", "lat", "lon", "rank", "share", "name_lc", "top"])
    for c in cities:
        w.writerow([c[0], c[1], c[2], c[3], c[4], c[5], rank[c[0]], share[c[0]], c[2].lower(), "true" if c[0] in top_ids else "false"])

with open(os.path.join(dst, "totals.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "cities", "world"])
    w.writerow([1, len(cities), 1])
