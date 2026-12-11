#!/usr/bin/env python3
"""Vérifie le site construit : `python3 site/build.py && python3 scripts/check-site.py`.

Trois contrôles sur `site/dist/`, bibliothèque standard seulement :
1. chaque lien interne (`href`, `src` commençant par `/`) mène à un fichier ;
2. chaque ancre (`#id`, sur la page ou sur une autre) existe dans la page visée ;
3. chaque page anglaise a sa page française et inversement.
Rend 1 et la liste des défauts s'il y en a.
"""

import sys
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit

DIST = Path(__file__).resolve().parent.parent / "site" / "dist"


class Page(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.ids: set[str] = set()
        self.links: list[str] = []

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if not value:
                continue
            if name in ("id", "name") and (name == "id" or tag == "a"):
                self.ids.add(value)
            elif name in ("href", "src"):
                self.links.append(value)


def target(path: str) -> Path | None:
    """Le fichier servi pour un chemin absolu du site, ou None."""
    p = DIST / unquote(path).lstrip("/")
    if p.is_dir():
        p = p / "index.html"
    return p if p.is_file() else None


def main() -> int:
    if not DIST.is_dir():
        print("site/dist is missing: run python3 site/build.py first")
        return 1
    pages: dict[Path, Page] = {}
    for f in sorted(DIST.rglob("*.html")):
        page = Page()
        page.feed(f.read_text(encoding="utf-8"))
        pages[f] = page

    faults: list[str] = []
    for f, page in pages.items():
        rel = f.relative_to(DIST)
        for link in page.links:
            u = urlsplit(link)
            if u.scheme or u.netloc or link.startswith(("mailto:", "data:")):
                continue
            if u.path:
                if not u.path.startswith("/"):
                    faults.append(f"{rel}: relative link {link!r} (write it from the root)")
                    continue
                dest = target(u.path)
                if dest is None:
                    faults.append(f"{rel}: {link!r} leads to no file")
                    continue
            else:
                dest = f
            if u.fragment and dest in pages and unquote(u.fragment) not in pages[dest].ids:
                faults.append(f"{rel}: anchor {link!r} does not exist in {dest.relative_to(DIST)}")

    en = {f.relative_to(DIST) for f in pages if f.relative_to(DIST).parts[0] != "fr"}
    fr = {f.relative_to(DIST / "fr") for f in pages if f.relative_to(DIST).parts[0] == "fr"}
    en.discard(Path("404.html"))  # une seule page d'erreur, servie pour les deux langues
    for only in sorted(en - fr):
        faults.append(f"{only}: no French page")
    for only in sorted(fr - en):
        faults.append(f"fr/{only}: no English page")

    for line in faults:
        print(line)
    print(f"{len(pages)} pages, {sum(len(p.links) for p in pages.values())} links, {len(faults)} faults")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
