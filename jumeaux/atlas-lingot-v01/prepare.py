#!/usr/bin/env python3
"""Prépare les CSV de l'annexe C pour `lingot import`.

`ord` donne la position de chaque ville dans chacun des quatre tris, dans
le monde (k = '*:<tri>') et dans son pays (k = '<code>:<tri>') : une page,
même lointaine, se lit par une plage d'index de taille exacte.
Les pays reçoivent leurs chiffres (nombre de villes, somme et maximum des
populations) ; `scopes` donne le nombre de villes de chaque portée.
Usage : prepare.py <dossier source> <dossier de sortie>
"""
import csv
import os
import sys

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
csv.field_size_limit(1 << 24)


def rows(name):
    with open(os.path.join(src, name), newline="", encoding="utf-8-sig") as f:
        r = csv.reader(f)
        head = [h.strip() for h in next(r)]
        for row in r:
            if row:
                yield dict(zip(head, row))


countries = sorted((c["code"], c["name"], c["region"], int(c["population"]), int(c["area"]))
                   for c in rows("countries.csv"))
cities = [(int(c["id"]), c["country"], c["name"], int(c["population"]),
           c["lat"].strip(), c["lon"].strip()) for c in rows("cities.csv")]
cities.sort()  # par identifiant : départage de chaque tri
n = len(cities)
pops = [c[3] for c in cities]
names = [c[2] for c in cities]
ctry = [c[1] for c in cities]
idx = range(n)

# Tris stables sur l'ordre des identifiants : l'égalité garde l'id croissant.
o_pa = sorted(idx, key=pops.__getitem__)
o_pd = sorted(idx, key=lambda i: -pops[i])
o_na = sorted(idx, key=names.__getitem__)
o_nd = sorted(idx, key=names.__getitem__, reverse=True)
# reverse=True garde aussi l'ordre d'origine des égaux (stabilité) : id croissant.


c_pd, seen = [0] * n, {}
for i in o_pd:  # rang de chaque ville dans son pays
    seen[ctry[i]] = seen.get(ctry[i], 0) + 1
    c_pd[i] = seen[ctry[i]]

count, total, top = {}, {}, {}
for i in idx:
    k = ctry[i]
    count[k] = count.get(k, 0) + 1
    total[k] = total.get(k, 0) + pops[i]
    if c_pd[i] == 1:
        top[k] = pops[i]

with open(os.path.join(out, "countries.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "code", "name", "region", "population", "area",
                "city_count", "city_pop", "top_pop"])
    for k, (code, name, region, pop, area) in enumerate(countries, 1):
        w.writerow([k, code, name, region, pop, area, count.get(code, 0),
                    total.get(code, 0), top.get(code, 0)])

with open(os.path.join(out, "scopes.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "code", "city_count"])
    w.writerow([1, "*", n])
    for k, c in enumerate(countries, 2):
        w.writerow([k, c[0], count.get(c[0], 0)])

def fr(v):
    return v.replace(".", ",")


with open(os.path.join(out, "cities.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "country", "name", "name_lower", "population", "lat", "lon",
                "lat_fr", "lon_fr", "rank", "sid"])
    w.writerows([c[0], c[1], c[2], c[2].lower(), c[3], c[4], c[5], fr(c[4]), fr(c[5]), c_pd[i], str(int(c[0]))]
                for i, c in enumerate(cities))

# ord : une ligne par (portée, tri, ville) ; k = '<portée>:<tri>', portée '*' ou code.
with open(os.path.join(out, "ord.csv"), "w", newline="", encoding="utf-8") as f:
    f.write("id,k,pos,city_id\n")
    k = 0
    ids = [c[0] for c in cities]
    for sort, order in (("name", o_na), ("-name", o_nd), ("population", o_pa), ("-population", o_pd)):
        seen = {}
        buf = []
        for p, i in enumerate(order, 1):
            k += 1
            buf.append("%d,*:%s,%d,%d\n" % (k, sort, p, ids[i]))
        f.write("".join(buf))
        buf = []
        for i in order:
            c = ctry[i]
            q = seen.get(c, 0) + 1
            seen[c] = q
            k += 1
            buf.append("%d,%s:%s,%d,%d\n" % (k, c, sort, q, ids[i]))
        f.write("".join(buf))

# Suggestions : pour chaque préfixe (nom en minuscules) partagé par plus de
# HOT villes, ses dix villes les plus peuplées ; les autres préfixes se lisent
# par la plage d'index de name_lower (au plus HOT lignes triées en mémoire).
HOT = 1000
lows = [c[2].lower() for c in cities]
hot, level, depth = set(), [i for i in idx], 0
while level:
    depth += 1
    cnt = {}
    for i in level:
        s = lows[i]
        if len(s) >= depth:
            p = s[:depth]
            cnt[p] = cnt.get(p, 0) + 1
    new = {p for p, v in cnt.items() if v > HOT}
    hot |= new
    level = [i for i in level if len(lows[i]) > depth and lows[i][:depth] in new]
top_of = {}
for i in o_pd:
    s = lows[i]
    for L in range(1, min(len(s), depth) + 1):
        p = s[:L]
        if p not in hot:
            break
        lst = top_of.setdefault(p, [])
        if len(lst) < 10:
            lst.append(cities[i][0])
with open(os.path.join(out, "hot_prefixes.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["id", "p", "rank", "city_id"])
    k = 0
    for p, lst in top_of.items():
        for r, cid in enumerate(lst, 1):
            k += 1
            w.writerow([k, p, r, cid])
