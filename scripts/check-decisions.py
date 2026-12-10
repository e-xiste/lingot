#!/usr/bin/env python3
"""Chaque décision prise depuis le recadrage du 10 décembre 2026 se confronte à
l'objectif du projet : son entrée dans docs/08-decisions.md porte un paragraphe
« Face à l'objectif. » (voir « La boussole » dans CLAUDE.md).

Usage : python3 scripts/check-decisions.py [chemin]   (code 1 si une entrée l'oublie)
"""
import re
import sys
from pathlib import Path

MARKER = "## Recadrage : les règles au service de l'objectif"
NEEDLE = "**Face à l'objectif.**"


def main() -> int:
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "docs/08-decisions.md"
    text = path.read_text(encoding="utf-8")
    start = text.find(MARKER)
    if start < 0:
        return 0  # copie antérieure au recadrage : rien à vérifier
    # Une entrée = un titre `## ` et tout ce qui suit jusqu'au `## ` suivant
    # (ses sous-titres `### ` en font partie).
    entries = re.split(r"(?m)^(?=## )", text[start:])
    missing = [e.splitlines()[0] for e in entries if e.strip() and NEEDLE not in e]
    for title in missing:
        print(f"docs/08-decisions.md: « {title.lstrip('# ')} » n'a pas de paragraphe {NEEDLE}", file=sys.stderr)
    if missing:
        print(
            "Ajoute à chaque entrée un paragraphe « **Face à l'objectif.** » : effet sur la rapidité de développement, "
            "le coût de développement, la performance de l'application, et la capacité à construire n'importe quelle "
            "application (voir « La boussole » dans CLAUDE.md).",
            file=sys.stderr,
        )
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
