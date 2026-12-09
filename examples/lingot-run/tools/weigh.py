#!/usr/bin/env python3
"""Poids des pages : site statique (`site/dist`) et site Lingot servi.

    python3 examples/lingot-run/tools/weigh.py http://127.0.0.1:8102

Pour chaque page : octets du HTML brut et compressé (gzip niveau 6 pour le
fichier statique, la réponse `Content-Encoding: gzip` de Lingot), puis le
total des pages. Bibliothèque standard seulement.
"""

import gzip
import sys
import urllib.request
from pathlib import Path

DIST = Path(__file__).resolve().parents[3] / "site" / "dist"


def served(base: str, path: str, enc: str) -> int:
    req = urllib.request.Request(base + path, headers={"Accept-Encoding": enc})
    with urllib.request.urlopen(req) as r:
        return len(r.read())


def main() -> None:
    base = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else "http://127.0.0.1:8102"
    tot = [0, 0, 0, 0]
    print(f"{'page':28} {'static':>8} {'gzip':>7} {'lingot':>8} {'gzip':>7}")
    for f in sorted(DIST.rglob("index.html")):
        path = "/" + f.parent.relative_to(DIST).as_posix() + "/"
        path = path.replace("/./", "/").replace("//", "/")
        raw = f.read_bytes()
        row = [len(raw), len(gzip.compress(raw, 6)), served(base, path, "identity"), served(base, path, "gzip")]
        tot = [a + b for a, b in zip(tot, row)]
        print(f"{path:28} {row[0]:>8} {row[1]:>7} {row[2]:>8} {row[3]:>7}")
    print(f"{'total':28} {tot[0]:>8} {tot[1]:>7} {tot[2]:>8} {tot[3]:>7}")


if __name__ == "__main__":
    main()
