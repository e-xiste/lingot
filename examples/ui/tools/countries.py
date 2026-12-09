"""Jeu de données de la vitrine : les pays de la norme ISO 3166-1.

Sources publiques installées avec le système, sans secret :
- /usr/share/iso-codes/json/iso_3166-1.json (paquet iso-codes, Debian) :
  noms, codes alpha-2 et alpha-3, code numérique, drapeau ;
- /usr/share/zoneinfo/zone.tab (base de fuseaux de l'IANA) : fuseaux de
  chaque pays ; la région est la première partie du premier fuseau
  (`Europe/Paris` donne `europe`).

Usage : python3 examples/ui/tools/countries.py > examples/ui/seed/countries.csv
puis `lingot import examples/ui/app --dir examples/ui/seed`.
"""

import csv
import json
import sys

ISO = "/usr/share/iso-codes/json/iso_3166-1.json"
ZONES = "/usr/share/zoneinfo/zone.tab"

zones = {}
with open(ZONES, encoding="utf-8") as f:
    for line in f:
        if line.startswith("#") or not line.strip():
            continue
        code, _coords, tz = line.rstrip("\n").split("\t")[:3]
        zones.setdefault(code, []).append(tz)

countries = json.load(open(ISO, encoding="utf-8"))["3166-1"]
countries.sort(key=lambda c: c["name"])
out = csv.writer(sys.stdout, lineterminator="\n")
out.writerow(["id", "name", "official_name", "alpha2", "alpha3", "code", "flag", "region", "zones", "zone"])
for i, c in enumerate(countries, start=1):
    tz = zones.get(c["alpha_2"], [])
    region = tz[0].split("/")[0].lower() if tz else ""
    out.writerow([
        i,
        c["name"],
        c.get("official_name", ""),
        c["alpha_2"],
        c["alpha_3"],
        int(c["numeric"]),
        c.get("flag", ""),
        region,
        len(tz),
        tz[0] if tz else "",
    ])
