#!/usr/bin/env python3
"""Prépare les CSV de l'annexe C pour `lingot import` : prep.py <source> <cible>.

Lingot n'a ni OFFSET ni fonctions de fenêtre : les positions de chaque tri
(global et par pays), le rang dans le pays, la part urbaine et les compteurs
sont calculés ici une fois, puis lus par index."""
import csv, sys, os

src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)
SORTS = ['-population', 'population', 'name', '-name']


def simple_lower(s):
    out = []
    for ch in s:
        l = ch.lower()
        out.append(l if len(l) == 1 else ('i' if ch == 'İ' else ch))
    return ''.join(out)


def num(t):
    # nombre JSON valide : '.5' -> '0.5', '-.5' -> '-0.5', '+1' -> '1'
    t = t.lstrip('+')
    if t.startswith('.'): t = '0' + t
    if t.startswith('-.'): t = '-0' + t[1:]
    if t.endswith('.'): t = t[:-1]
    return t or '0'


def read(name):
    with open(os.path.join(src, name), newline='', encoding='utf-8-sig') as f:
        r = csv.reader(f)
        head = next(r)
        return head, list(r)


_, crows = read('countries.csv')
countries = {}
for code, name, region, pop, area in crows:
    countries[code] = [code, name, region, int(pop), int(area)]

_, rows = read('cities.csv')
# id, country, name, population, lat, lon
cities = [(int(r[0]), r[1], r[2], int(r[3]), r[4].strip(), r[5].strip()) for r in rows]
del rows
N = len(cities)


def orders(lst):
    pd = sorted(lst, key=lambda c: (-c[3], c[0]))
    pa = sorted(lst, key=lambda c: (c[3], c[0]))
    na = sorted(lst, key=lambda c: (c[2], c[0]))
    nd = sorted(lst, key=lambda c: c[0])
    nd.sort(key=lambda c: c[2], reverse=True)
    return [pd, pa, na, nd]


by_country = {}
for c in cities:
    by_country.setdefault(c[1], []).append(c)

lists = []  # id, k, n
ord_f = open(os.path.join(dst, 'ord.csv'), 'w', newline='', encoding='utf-8')
ow = csv.writer(ord_f, lineterminator='\n')
ow.writerow(['id', 'list_id', 'pos', 'city_id'])
oid = 0
for s, seq in zip(SORTS, orders(cities)):
    lid = len(lists) + 1
    lists.append((lid, s + ':*', N))
    for i, c in enumerate(seq, 1):
        oid += 1
        ow.writerow([oid, lid, i, c[0]])
rank, share = {}, {}
for code in sorted(countries):
    lst = by_country.get(code, [])
    urban = sum(c[3] for c in lst)
    os_ = orders(lst)
    countries[code] += [len(lst), urban, os_[0][0][3] if lst else 0]
    for i, c in enumerate(os_[0], 1):
        rank[c[0]] = i
        # part en centièmes de pour cent, arrondie au plus proche (moitié vers le haut)
        h = (c[3] * 20000 + urban) // (2 * urban) if urban else 0
        share[c[0]] = '%d.%02d' % (h // 100, h % 100)
    for s, seq in zip(SORTS, os_):
        lid = len(lists) + 1
        lists.append((lid, s + ':' + code, len(seq)))
        for i, c in enumerate(seq, 1):
            oid += 1
            ow.writerow([oid, lid, i, c[0]])
ord_f.close()

with open(os.path.join(dst, 'lists.csv'), 'w', newline='', encoding='utf-8') as f:
    w = csv.writer(f, lineterminator='\n')
    w.writerow(['id', 'k', 'n'])
    w.writerows(lists)

with open(os.path.join(dst, 'countries.csv'), 'w', newline='', encoding='utf-8') as f:
    w = csv.writer(f, lineterminator='\n')
    w.writerow(['id', 'code', 'name', 'region', 'population', 'area', 'city_count', 'urban', 'top_pop'])
    for i, code in enumerate(sorted(countries), 1):
        w.writerow([i] + countries[code])

with open(os.path.join(dst, 'cities.csv'), 'w', newline='', encoding='utf-8') as f:
    w = csv.writer(f, lineterminator='\n')
    w.writerow(['id', 'country', 'name', 'name_lower', 'population', 'lat', 'lon', 'lat_fr', 'lon_fr',
                'rank', 'share', 'sid'])
    for c in cities:
        w.writerow([c[0], c[1], c[2], simple_lower(c[2]), c[3], num(c[4]), num(c[5]),
                    c[4].replace('.', ','), c[5].replace('.', ','), rank[c[0]], share[c[0]], c[0]])

with open(os.path.join(dst, 'seq.csv'), 'w', newline='', encoding='utf-8') as f:
    f.write('id,n\n1,0\n')
