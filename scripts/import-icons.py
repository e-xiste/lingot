#!/usr/bin/env python3
"""Import des icônes d'ExhaustiveUI dans Lingot (9 décembre 2026).

ExhaustiveUI est MIT : Copyright (c) 2026 e-xiste, (c) 2026 OpenNG,
(c) 2016-2026 PrimeTek. Accord du propriétaire, le 8 décembre 2026, pour en
reprendre les thèmes, les styles et les icônes (docs/08-decisions.md).

Lit `packages/icons/data/{round,sharp,aliases}.json` d'ExhaustiveUI, sans y
écrire, et produit `crates/lingot-ui/data/icons.z` : un texte compressé
(zlib, niveau 9) que `lingot-ui` décompresse à la première icône lue.

Une ligne par icône :  nom TAB trait-round TAB plein-round TAB trait-sharp
TAB plein-sharp (plein vide : icône linéaire, dont le plein est le trait
tracé à l'épaisseur Bold). Puis les noms de la police OpenNG Icons qui ont
changé :  `>ancien TAB nouveau TAB 1|0` (1 : la variante pleine), et les
logos de marques retirés :  `!nom`.

Usage : python3 scripts/import-icons.py /chemin/vers/exhaustive-ui
"""
import json
import os
import sys
import zlib

if len(sys.argv) != 2:
    raise SystemExit("usage: python3 scripts/import-icons.py <exhaustive-ui>")
src = os.path.join(sys.argv[1], "packages", "icons", "data")
here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(here, "..", "crates", "lingot-ui", "data", "icons.z")

round_ = json.load(open(os.path.join(src, "round.json"), encoding="utf-8"))
sharp = json.load(open(os.path.join(src, "sharp.json"), encoding="utf-8"))
aliases = json.load(open(os.path.join(src, "aliases.json"), encoding="utf-8"))
if sorted(round_) != sorted(sharp):
    raise SystemExit("round.json and sharp.json name different icons")

lines = []
for name in sorted(round_):
    r, s = round_[name], sharp[name]
    for d in (r["stroke"], r["solid"] or "", s["stroke"], s["solid"] or ""):
        if "\t" in d or "\n" in d or '"' in d or "<" in d or "&" in d:
            raise SystemExit(f"{name}: unexpected character in a path")
    lines.append("\t".join([name, r["stroke"], r["solid"] or "", s["stroke"], s["solid"] or ""]))
for old, to in sorted(aliases["renamed"].items()):
    if to["icon"] not in round_:
        raise SystemExit(f"alias {old} -> unknown icon {to['icon']}")
    lines.append(f">{old}\t{to['icon']}\t{1 if to['solid'] else 0}")
for brand in sorted(aliases["removed"]):
    lines.append(f"!{brand}")
text = ("\n".join(lines) + "\n").encode("utf-8")
blob = zlib.compress(text, 9)
open(out, "wb").write(blob)
print(f"{len(round_)} icons, {len(text)} bytes, {len(blob)} compressed")
