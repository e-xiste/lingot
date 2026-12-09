#!/usr/bin/env python3
"""Compare le site statique (`site/dist`, fait par `python3 site/build.py`) et
l'application Lingot servie en local.
`LINGOT_DIST` désigne un autre dossier que `site/dist`.

    python3 examples/lingot-run/tools/compare.py http://127.0.0.1:8102

Pour chaque adresse du site statique : le statut rendu par Lingot, puis,
pour une page, le texte montré (titre, description, rail, contenu, pied de
page), le code des blocs et les liens, comparés après normalisation
(références décodées, espaces réduits). Le sitemap est comparé aussi.
Bibliothèque standard seulement. Sortie : une ligne par écart, puis un bilan.
"""

import html
import os
import re
import sys
import urllib.error
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
DIST = Path(os.environ.get("LINGOT_DIST", REPO / "site" / "dist"))
ISOLATES = dict.fromkeys(map(ord, "⁦⁧⁨⁩"))


class Text(HTMLParser):
    """Le texte montré, les blocs de code et les liens d'une page."""

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.words: list[str] = []
        self.codes: list[str] = []
        self.links: list[str] = []
        self.meta: dict[str, str] = {}
        self.pre = 0
        self.skip = 0
        self.title = False

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "pre":
            self.pre += 1
            self.codes.append("")
        if tag in ("style", "script"):
            self.skip += 1
        if tag == "title":
            self.title = True
        if tag == "meta" and a.get("name") == "description":
            self.meta["description"] = a.get("content", "")
        if tag == "link" and a.get("rel") in ("canonical",):
            self.meta["canonical"] = a.get("href", "")
        if tag == "a" and a.get("href"):
            self.links.append(a["href"])

    def handle_endtag(self, tag):
        if tag == "pre":
            self.pre -= 1
        if tag in ("style", "script"):
            self.skip -= 1
        if tag == "title":
            self.title = False

    def handle_data(self, data):
        if self.skip:
            return
        if self.title:
            self.meta["title"] = data
            return
        if self.pre:
            self.codes[-1] += data
        else:
            self.words.extend(data.translate(ISOLATES).split())


def read(html_text: str) -> Text:
    p = Text()
    p.feed(html_text)
    return p


def fetch(base: str, path: str) -> tuple[int, str, dict]:
    req = urllib.request.Request(base + path, headers={"Accept-Encoding": "identity"})
    try:
        with urllib.request.urlopen(req) as r:
            return r.status, r.read().decode("utf-8", "replace"), dict(r.headers)
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", "replace"), dict(e.headers)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def main() -> None:
    base = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else "http://127.0.0.1:8102"
    urllib.request.install_opener(urllib.request.build_opener(NoRedirect))
    faults = 0
    pages = files = 0
    for f in sorted(DIST.rglob("*")):
        if f.is_dir() or f.name == "_headers":
            continue
        rel = "/" + f.relative_to(DIST).as_posix()
        if rel == "/404.html":
            continue
        if f.name == "index.html":
            url = rel[: -len("index.html")]
            pages += 1
        else:
            url = rel
            files += 1
        status, body, headers = fetch(base, url)
        if status != 200:
            # Les feuilles et polices sont servies sous /static/ par Lingot.
            moved = "/static/" + f.name
            if url.startswith(("/fonts/", "/site.css", "/components.")):
                s2, _, _ = fetch(base, moved)
                if s2 == 200:
                    print(f"moved   {url} -> {moved}")
                    continue
            print(f"status  {url}: {status}")
            faults += 1
            continue
        if f.name != "index.html":
            if f.name in ("sitemap.xml",):
                a = sorted(re.findall(r"<loc>([^<]+)</loc>", f.read_text()))
                b = sorted(re.findall(r"<loc>([^<]+)</loc>", body))
                if a != b:
                    print(f"sitemap differs: static only {sorted(set(a) - set(b))}, lingot only {sorted(set(b) - set(a))}")
                    faults += 1
            elif f.suffix in (".txt",) and f.read_text() != body:
                print(f"content {url} differs")
                faults += 1
            continue
        a, b = read(f.read_text(encoding="utf-8")), read(body)
        for k in ("title", "description", "canonical"):
            if a.meta.get(k, "").strip() != b.meta.get(k, "").strip():
                print(f"{k:8}{url}: {a.meta.get(k)!r} != {b.meta.get(k)!r}")
                faults += 1
        if a.words != b.words:
            i = next((i for i, (x, y) in enumerate(zip(a.words, b.words)) if x != y), min(len(a.words), len(b.words)))
            print(f"text    {url}: word {i}: {' '.join(a.words[i - 5 : i + 8])!r} != {' '.join(b.words[i - 5 : i + 8])!r}")
            faults += 1
        if a.codes != b.codes:
            n = sum(1 for x, y in zip(a.codes, b.codes) if x != y) + abs(len(a.codes) - len(b.codes))
            print(f"code    {url}: {n} block(s) differ")
            faults += 1
        if a.links != b.links:
            diff = [(x, y) for x, y in zip(a.links, b.links) if x != y][:3]
            print(f"links   {url}: {len(a.links)} vs {len(b.links)}, first differences {diff}")
            faults += 1
    print(f"{pages} pages and {files} files compared, {faults} difference(s)")
    sys.exit(1 if faults else 0)


if __name__ == "__main__":
    main()
