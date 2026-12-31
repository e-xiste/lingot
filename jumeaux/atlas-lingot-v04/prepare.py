"""Prépare l'import : lit countries.csv et cities.csv, ajoute les colonnes dérivées.

Usage : prepare.py <dossier source> <dossier cible>
"""
import csv
import os
import sys
from operator import itemgetter


def lower(text):
    """Minuscules caractère par caractère ; même règle que `fold` dans functions.lingot."""
    if "Σ" in text or "İ" in text:
        text = text.replace("Σ", "σ").replace("İ", "i")
    return text.lower()


def main(source, target):
    csv.field_size_limit(1 << 24)
    by_country = {}
    cities = []
    with open(os.path.join(source, "cities.csv"), encoding="utf-8-sig", newline="") as f:
        reader = csv.reader(f)
        pick = itemgetter(*map(next(reader).index, ("id", "country", "name", "population", "lat", "lon")))
        for row in reader:
            if row:
                city = pick(row)
                by_country.setdefault(city[1], []).append((-int(city[3]), int(city[0])))
                cities.append(city)

    ranks = {}
    for places in by_country.values():
        places.sort()
        for rank, (_, city_id) in enumerate(places, 1):
            ranks[city_id] = rank

    with open(os.path.join(target, "cities.csv"), "w", encoding="utf-8", newline="") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(("id", "country", "name", "name_lower", "population", "rank", "lat", "lon"))
        writer.writerows(
            (i, country, name, lower(name), population, ranks[int(i)], lat, lon)
            for i, country, name, population, lat, lon in cities
        )

    with open(os.path.join(source, "countries.csv"), encoding="utf-8-sig", newline="") as f, \
            open(os.path.join(target, "countries.csv"), "w", encoding="utf-8", newline="") as out:
        fields = ("code", "name", "region", "population", "area")
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(("id",) + fields + ("city_count", "urban_population", "top_population"))
        # Identifiants dans l'ordre du code : à égalité de nom ou de population, un ordre stable.
        for i, k in enumerate(sorted(csv.DictReader(f), key=itemgetter("code")), 1):
            places = by_country.get(k["code"], [(0, 0)])
            count = len(by_country.get(k["code"], ()))
            writer.writerow([i, *(k[c] for c in fields), count, -sum(p for p, _ in places), -places[0][0]])

    with open(os.path.join(target, "worlds.csv"), "w", encoding="utf-8") as f:
        f.write(f"id,city_count\n1,{len(cities)}\n")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
