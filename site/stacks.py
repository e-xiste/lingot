#!/usr/bin/env python3
"""Écrit la page « Lingot face aux autres piles » : une colonne par pile, sur les mêmes démos.

Appelé par `site/compare.py` (écriture et `--check`), ou seul : `python3 site/stacks.py`.
Lit `site/compare/stacks/stacks.json` (piles, démos, campagnes, libellés repris de
`site/compare/<démo>.json`) et les pages sources `site/compare/stacks/stacks.{fr,en}.html`.

Blocs (`<démo>` : une clé de `demos`) :
    {{stacks measures todo}}           import, disque, démarrage à froid, mémoire, processus
    {{stacks throughput todo 64}}      débit de chaque scénario, la meilleure pile en gras
    {{stacks latency todo 64}}         p99 de chaque scénario
    {{stacks weight todo}}             poids transmis des pages
    {{stacks size todo}}               lignes écrites, dépendances

La meilleure valeur d'une ligne est en gras, avec toute autre à moins de 5 % d'elle : en dessous,
l'écart ne se distingue pas du bruit. Un point invalide s'écrit « invalide », jamais un nombre.
Bibliothèque standard seulement.
"""

import json
import re
import sys
from pathlib import Path

import compare as c

SRC = c.SRC / "stacks"
X = {
    "fr": {"invalid": "invalide", "mem_rest": "Mémoire après six minutes de repos", "cold_first": "Démarrage à froid, base à lancer", "cold_last": "Démarrage à froid, base déjà lancée"},
    "en": {"invalid": "invalid", "mem_rest": "Memory after six minutes at rest", "cold_first": "Cold start, database to launch", "cold_last": "Cold start, database already running"},
}


class Stacks:
    def __init__(self) -> None:
        self.cfg = json.loads((SRC / "stacks.json").read_text(encoding="utf-8"))
        self.stacks = self.cfg["piles"]  # clé -> nom affiché, dans l'ordre des colonnes
        self.data, self.labels = {}, {}
        for demo, d in self.cfg["demos"].items():
            self.labels[demo] = json.loads((c.SRC / f"{demo}.json").read_text(encoding="utf-8"))
            self.data[demo] = {}
            for stack, name in d["campagnes"].items():
                side = json.loads((c.MESURES / f"{name}.json").read_text(encoding="utf-8"))
                declared = set(d.get("invalides", {}).get(stack, []))
                if set(side["invalid"]) != declared:
                    sys.exit(f"stacks: {name} has invalid points ({', '.join(side['invalid']) or 'none'}); "
                             f'declare exactly these in "invalides" of {demo}.{stack} to publish')
                self.data[demo][stack] = side

    def title(self, lang: str, demo: str, kind: str, key: str) -> str:
        v = self.labels[demo][kind][key][lang]
        return v[0] if isinstance(v, list) else v

    def row(self, lang: str, title: str, values: list, lower: bool, show) -> list[str]:
        known = [v for v in values if v is not None]
        best = (min if lower else max)(known) if known else 0

        def cell(v) -> str:
            if v is None:
                return X[lang]["invalid"]
            close = v <= best * c.EQUIV if lower else v * c.EQUIV >= best
            return f"<strong>{show(v)}</strong>" if close else show(v)

        return [title, *map(cell, values)]

    def table(self, lang: str, demo: str, first: str, rows: list[list[str]]) -> str:
        return c.table([c.T[lang][first], *(self.stacks[s] for s in self.data[demo])], rows)

    # ---------- blocs ----------

    def measures(self, lang: str, demo: str) -> str:
        L, sides = c.T[lang], list(self.data[demo].values())
        unit = lambda d, u: lambda v: f"{c.num(lang, v, d)} {u}"  # noqa: E731
        mb, top = unit(1, L["mb"]), str(sides[0]["top_level"])
        reads = [s for s in sides[0]["scenarios"] if s not in self.labels[demo].get("ecriture", [])
                 and top in sides[0]["scenarios"][s]["levels"]]
        cold = lambda x, i: list(x["cold_start"].values())[i]["median_ms"]  # noqa: E731
        mem = lambda k: lambda x: x["memory"][k]["unique_mb"]  # noqa: E731
        read_max = lambda x: max(x["scenarios"][s]["levels"][top]["memory_max"]["unique_mb"] for s in reads)  # noqa: E731
        spec = [
            (L["import"], lambda x: x["import"]["seconds"], unit(1, "s")),
            (L["disk"], lambda x: x["disk"]["mb"], mb),
            (X[lang]["cold_first"], lambda x: cold(x, 0), unit(0, "ms")),
            (X[lang]["cold_last"], lambda x: cold(x, -1), unit(0, "ms")),
            (L["mem_idle"], mem("idle"), mb),
            (L["mem_read"].format(n=top), read_max, mb),
            (L["mem_max"], mem("under_load_max"), mb),
            (X[lang]["mem_rest"], mem("after_rest"), mb),
            (L["procs"], lambda x: x["processes"]["count"], lambda v: c.num(lang, v)),
        ]
        return self.table(lang, demo, "measure", [self.row(lang, t, [f(x) for x in sides], True, show) for t, f, show in spec])

    def scenarios(self, lang: str, demo: str, level: str, key: str, lower: bool, show) -> str:
        sides, rows = list(self.data[demo].values()), []
        out = self.labels[demo].get("hors_comparaison", [])
        for s, x in sides[0]["scenarios"].items():
            if level not in x["levels"] or s in out:
                continue
            values = [None if f"{s}@{level}" in y["invalid"] else y["scenarios"][s]["levels"][level][key] for y in sides]
            rows.append(self.row(lang, self.title(lang, demo, "scenarios", s), values, lower, show))
        return self.table(lang, demo, "scenario", rows)

    def throughput(self, lang: str, demo: str, level: str) -> str:
        return self.scenarios(lang, demo, level, "throughput_rps", False, lambda v: c.num(lang, v))

    def latency(self, lang: str, demo: str, level: str) -> str:
        return self.scenarios(lang, demo, level, "latency_p99_ms", True, lambda v: f"{c.ms(lang, v)} ms")

    def weight(self, lang: str, demo: str) -> str:
        sides = list(self.data[demo].values())
        rows = [self.row(lang, self.title(lang, demo, "pages", k), [x["page_weight"][k]["total_wire_bytes"] for x in sides],
                         True, lambda v: c.num(lang, v)) for k in sides[0]["page_weight"]]
        return self.table(lang, demo, "page", rows)

    def size(self, lang: str, demo: str) -> str:
        L, sides = c.T[lang], [x["livrable"] for x in self.data[demo].values()]
        rows = [
            self.row(lang, L["lines"], [x["ecrit"]["total"]["lines"] for x in sides], True, lambda v: c.num(lang, v)),
            self.row(lang, L["deps_n"], [x["dependances_nombre"] for x in sides], True, lambda v: c.num(lang, v)),
            self.row(lang, L["deps_mb"], [x["dependances_mb"] for x in sides], True, lambda v: f"{c.num(lang, v, 1)} {L['mb']}"),
        ]
        return self.table(lang, demo, "measure", rows)

    # ---------- page ----------

    def render(self, lang: str) -> str:
        src = SRC / f"stacks.{lang}.html"
        head, body = src.read_text(encoding="utf-8").split("\n---\n", 1)
        blocks = {k: getattr(self, k) for k in ("measures", "throughput", "latency", "weight", "size")}

        def block(m: re.Match) -> str:
            if m.group(1) not in blocks:
                sys.exit(f"{src}: unknown block {m.group(0)}")
            return blocks[m.group(1)](lang, *m.group(2).split())

        body = re.sub(r"\{\{stacks ([a-z]+)((?: [A-Za-z0-9]+)*)\}\}", block, body)
        return f"{head}\nsource: site/compare/stacks/{src.name}, written here by site/compare.py (edit the source, not this file)\n---\n{body}"

    def outputs(self) -> dict[Path, str]:
        return {c.ROOT / "pages" / lang / "demos-stacks.html": self.render(lang) for lang in ("fr", "en")}


if __name__ == "__main__":
    for path, text in Stacks().outputs().items():
        path.write_text(text, encoding="utf-8")
        print(path.relative_to(c.ROOT.parent))
