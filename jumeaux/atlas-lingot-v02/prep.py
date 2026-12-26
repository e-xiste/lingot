"""Prépare les CSV de l'annexe C pour `lingot import` : ajoute les identifiants,
les rangs précalculés (tri et pagination par plage d'index) et les compteurs."""
import csv
import os
import sys

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
SORTS = ["-population", "population", "name", "-name"]

with open(os.path.join(src, "countries.csv"), newline="", encoding="utf-8") as f:
    countries = list(csv.DictReader(f))
with open(os.path.join(src, "cities.csv"), newline="", encoding="utf-8") as f:
    rd = csv.reader(f)
    head = next(rd)
    ix = {h: i for i, h in enumerate(head)}
    cities = []
    for r in rd:
        cities.append((int(r[ix["id"]]), r[ix["country"]], r[ix["name"]], int(r[ix["population"]]), r[ix["lat"]], r[ix["lon"]]))

keys = {
    "-population": lambda c: (-c[3], c[0]),
    "population": lambda c: (c[3], c[0]),
    "name": lambda c: (c[2], c[0]),
    "-name": None,
}
orders = {}
for s in ("-population", "population", "name"):
    orders[s] = sorted(cities, key=keys[s])
# name descending, ties by id ascending
byname_desc = sorted(cities, key=lambda c: c[0])
byname_desc.sort(key=lambda c: c[2], reverse=True)
orders["-name"] = byname_desc

countries.sort(key=lambda k: (k["name"], k["code"]))
codes = [k["code"] for k in countries]
count = {c: 0 for c in codes}
urban = {c: 0 for c in codes}
toppop = {c: 0 for c in codes}
for c in cities:
    count[c[1]] += 1
    urban[c[1]] += c[3]
    if c[3] > toppop[c[1]]:
        toppop[c[1]] = c[3]

with open(os.path.join(out, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["id", "code", "name", "region", "population", "area", "city_count", "urban", "toppop"])
    for i, k in enumerate(countries, 1):
        w.writerow([i, k["code"], k["name"], k["region"], k["population"], k["area"], count[k["code"]], urban[k["code"]], toppop[k["code"]]])

# buckets : un par (tri, pays) et (tri, tous)
bid = {}
with open(os.path.join(out, "buckets.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["id", "sort", "country", "n"])
    n = 0
    for s in SORTS:
        n += 1
        bid[(s, "*")] = n
        w.writerow([n, s, "*", len(cities)])
        for c in codes:
            n += 1
            bid[(s, c)] = n
            w.writerow([n, s, c, count[c]])

rank_in_country = {}
with open(os.path.join(out, "ord.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["id", "b", "r", "city_id"])
    oid = 0
    for s in SORTS:
        g = bid[(s, "*")]
        per = {}
        rows = []
        for r, c in enumerate(orders[s], 1):
            oid += 1
            rows.append((oid, g, r, c[0]))
            k = per.get(c[1], 0) + 1
            per[c[1]] = k
            oid += 1
            rows.append((oid, bid[(s, c[1])], k, c[0]))
            if s == "-population":
                rank_in_country[c[0]] = k
        w.writerows(rows)

with open(os.path.join(out, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["id", "country", "name", "population", "lat", "lon", "lat_fr", "lon_fr", "crank"])
    w.writerows((c[0], c[1], c[2], c[3], c[4], c[5], c[4].replace(".", ","), c[5].replace(".", ","), rank_in_country[c[0]]) for c in cities)
