#!/usr/bin/env python3
"""Ne garde, dans crates/lingot-ui/data/<préréglage>.tokens (aura, lara,
material, nora), que les jetons qu'une
feuille de Lingot peut lire : ceux que nomment les `dt('...')` des feuilles
de crates/lingot-ui/data, ceux des variables Tailwind (couleurs `primary`,
`surface`, palettes, rayons) et, de proche en proche, ceux qu'ils citent
entre accolades. À relancer après scripts/import-exhaustive-ui.mjs.

Usage : python3 scripts/prune-ui-tokens.py
"""
import glob
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "lingot-ui", "data")
PRESETS = ["aura", "lara", "material", "nora"]


def prune(path):
    lines = open(path, encoding="utf-8").read().splitlines()
    tokens = {}
    for line in lines:
        if line.startswith("#") or not line.strip():
            continue
        kind, key, value = line.split(" ", 2)
        tokens.setdefault(key, []).append((kind, value))

    roots = set()
    for css in glob.glob(os.path.join(ROOT, "*.css")) + glob.glob(os.path.join(ROOT, "exhaustive", "*.css")):
        roots.update(k for k in re.findall(r"dt\('([^']+)'\)", open(css, encoding="utf-8").read()) if k != "...")
    # Variables Tailwind liées aux jetons (theme.rs, `var_token`), et les
    # primitives : la palette primaire se choisit dans `lingot.toml`.
    for key, defs in tokens.items():
        if key.startswith(("primary.", "surface.", "border.radius.")) or any(k == "p" for k, _ in defs):
            roots.add(key)

    # Jetons propres à Lingot (`lingot.tokens`, `lingot-<préréglage>.tokens`,
    # lus après le préréglage) : ils ne manquent pas, et ce qu'ils citent
    # entre accolades reste (12 décembre 2026 : `map.tile.filter` n'existe
    # que là).
    own = set()
    preset = os.path.basename(path).split(".")[0]
    for extra in ("lingot.tokens", f"lingot-{preset}.tokens"):
        extra = os.path.join(ROOT, extra)
        if not os.path.exists(extra):
            continue
        for line in open(extra, encoding="utf-8").read().splitlines():
            if line.startswith("#") or not line.strip():
                continue
            _, key, value = line.split(" ", 2)
            own.add(key)
            roots.update(re.findall(r"\{([^}]+)\}", value))
    roots -= {r for r in roots if r in own and r not in tokens}

    keep = set()
    todo = list(roots)
    while todo:
        key = todo.pop()
        if key in keep or key not in tokens:
            continue
        keep.add(key)
        for _, value in tokens[key]:
            todo.extend(re.findall(r"\{([^}]+)\}", value))

    missing = sorted(r for r in roots if r not in tokens)
    if missing:
        raise SystemExit(f"{path}: unknown tokens: {missing}")

    out = []
    for line in lines:
        if line.startswith("#") or not line.strip():
            out.append(line)
            continue
        if line.split(" ", 2)[1] in keep:
            out.append(line)
    open(path, "w", encoding="utf-8").write("\n".join(out) + "\n")
    print(f"{os.path.basename(path)}: {len(keep)} of {len(tokens)} tokens kept")


for preset in PRESETS:
    prune(os.path.join(ROOT, f"{preset}.tokens"))
