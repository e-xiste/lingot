#!/usr/bin/env python3
"""Vérifie le site construit : `python3 site/build.py && python3 scripts/check-site.py`.

Six contrôles sur `site/dist/`, bibliothèque standard seulement :
1. chaque lien interne (`href`, `src` commençant par `/`) mène à un fichier ;
2. chaque ancre (`#id`, sur la page ou sur une autre) existe dans la page visée ;
3. chaque page anglaise a sa page française et inversement ;
4. les pages de comparaison (`/demos/<démo>/`) sont celles que `site/compare.py`
   produit depuis `mesures/` et `site/compare/` ;
5. chacune a les sections attendues, dans les deux langues, et la page des
   démos y mène ;
6. aucun lien ne vise une jumelle Symfony qui n'est pas en ligne.
Rend 1 et la liste des défauts s'il y en a.
"""

import sys
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit

SITE = Path(__file__).resolve().parent.parent / "site"
DIST = SITE / "dist"
# Sections d'une page de comparaison : mêmes ancres dans les deux langues.
COMPARE_IDS = ("try", "protocol", "development", "runtime", "symfony-better", "lingot-better", "limits", "sources")
# Jumelles Symfony servies en ligne. Une adresse `*-symfony.lingot.run` absente d'ici est un lien mort.
SYMFONY_LIVE = {"todo-symfony.lingot.run", "reservations-symfony.lingot.run", "fil-symfony.lingot.run", "notes-symfony.lingot.run", "atlas-symfony.lingot.run"}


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
            if u.netloc.endswith("-symfony.lingot.run") and u.netloc not in SYMFONY_LIVE:
                faults.append(f"{rel}: {link!r} is not online (add it to SYMFONY_LIVE once it is)")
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

    sys.path.insert(0, str(SITE))
    import compare  # site/compare.py

    faults += [f"{path}: out of date, run python3 site/compare.py" for path in compare.stale()]
    for cfg in sorted((SITE / "compare").glob("*.json")):
        path = f"demos/{cfg.stem}"
        for rel in (Path(path) / "index.html", Path("fr") / path / "index.html"):
            page = pages.get(DIST / rel)
            if page is None:
                faults.append(f"{rel}: comparison page not built")
                continue
            faults += [f"{rel}: section #{i} is missing" for i in COMPARE_IDS if i not in page.ids]
        for rel, href in ((Path("demos/index.html"), f"/{path}/"), (Path("fr/demos/index.html"), f"/fr/{path}/")):
            if href not in pages[DIST / rel].links:
                faults.append(f"{rel}: no link to {href}")

    for line in faults:
        print(line)
    print(f"{len(pages)} pages, {sum(len(p.links) for p in pages.values())} links, {len(faults)} faults")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
