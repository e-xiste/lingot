#!/usr/bin/env python3
"""Assemble le site lingot.run : `python3 site/build.py` écrit `site/dist/`.

Une page est un fichier de `pages/` : un en-tête `clé: valeur`, une ligne
`---`, puis du HTML. Les blocs de code s'écrivent entre ``` et sont échappés
et colorés ici. Bibliothèque standard seulement, aucun JavaScript produit.
"""

import html
import re
import shutil
from pathlib import Path

ROOT = Path(__file__).parent
DIST = ROOT / "dist"
GITHUB = "https://github.com/e-xiste/lingot"
ORIGIN = "https://lingot.run"

KEYWORDS = (
    "select from where join left on and or not is null in exists between as order group by "
    "limit page insert update delete into values set returning table enum view action policy "
    "predicate expose render layout load begin end check else let return returns one "
    "primary key references unique default cascade restrict conflict do nothing filter "
    "public authenticated get post status asc desc nulls first last true false array"
).split()

LINGOT = re.compile(
    r"(?P<c>--[^\n]*)|(?P<s>'(?:[^'\n]|'')*'|\"[^\"\n]*\")|(?P<p>:[a-z_][a-z0-9_]*)"
    r"|(?P<k>\b(?:" + "|".join(KEYWORDS) + r")\b)"
)
TEMPLATE = re.compile(r"(?P<p>\{\{.*?\}\})|(?P<k>lingot-[a-z]+)")
SHELL = re.compile(r"(?P<c>(?m:^#[^\n]*))")
TOML = re.compile(r"(?P<c>#[^\n]*)|(?P<s>\"[^\"\n]*\")|(?P<k>(?m:^\[[a-z]+\]))")
GRAMMARS = {"lingot": LINGOT, "html": TEMPLATE, "sh": SHELL, "toml": TOML}


def highlight(code: str, lang: str) -> str:
    grammar = GRAMMARS.get(lang)
    if grammar is None:
        return html.escape(code)
    out, pos = [], 0
    for m in grammar.finditer(code):
        out.append(html.escape(code[pos : m.start()]))
        out.append(f'<span class="t-{m.lastgroup}">{html.escape(m.group())}</span>')
        pos = m.end()
    out.append(html.escape(code[pos:]))
    return "".join(out)


def render_code(body: str) -> str:
    def block(m: re.Match) -> str:
        lang = m.group(1) or "text"
        return f'<pre class="code" data-lang="{lang}"><code>{highlight(m.group(2), lang)}</code></pre>'

    return re.sub(r"(?ms)^```([a-z]*)\n(.*?)\n```$", block, body)


def icon(name: str) -> str:
    paths = {
        "home": '<path d="M3 11 12 3l9 8v10h-6v-6H9v6H3z"/>',
        "docs": '<path d="M5 3h10l4 4v14H5z"/><path d="M9 11h6M9 15h6"/>',
        "poc": '<path d="M4 20V10M10 20V4M16 20v-8M21 20H3"/>',
        "github": '<path d="M9 19c-4 1.2-4-2-6-2.5M15 21v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1-.3-3.5 1.3a12 12 0 0 0-6.2 0C6.4 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.700 5.500 6-.6.6-.6 1.2-.5 2V21"/>',
    }
    return (
        '<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" '
        f'stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">{paths[name]}</svg>'
    )


LOGO = (
    '<svg viewBox="0 0 48 32" width="48" height="32" aria-hidden="true">'
    '<path d="M11 4h26l9 24H2z" fill="#ffc832"/><path d="M11 4h26l2.600 7H8.400z" fill="#ffe08a"/></svg>'
)

RAIL = [("home", "/", "Accueil", "home"), ("docs", "/docs/", "Docs", "docs"), ("poc", "/poc/", "POC", "poc")]

DOCS = [
    ("/docs/", "Démarrer"),
    ("/docs/langage/", "Le langage"),
    ("/docs/agents/", "Brancher un agent"),
    ("/docs/commandes/", "Commandes et production"),
]


def rail(section: str) -> str:
    items = []
    for key, href, label, ico in RAIL:
        current = ' aria-current="page"' if key == section else ""
        items.append(f'<a href="{href}"{current}>{icon(ico)}<span>{label}</span></a>')
    items.append(f'<a class="rail-out" href="{GITHUB}">{icon("github")}<span>GitHub</span></a>')
    return (
        '<header class="rail"><a class="rail-logo" href="/" aria-label="Lingot, accueil">'
        f'{LOGO}</a><nav aria-label="Principale">{"".join(items)}</nav></header>'
    )


def docs_nav(path: str) -> str:
    links = "".join(
        f'<li><a href="{href}"{" aria-current=\"page\"" if href == path else ""}>{label}</a></li>'
        for href, label in DOCS
    )
    return f'<nav class="docnav" aria-label="Documentation"><p>Documentation</p><ul>{links}</ul></nav>'


def toc(body: str) -> str:
    heads = re.findall(r'<h2 id="([^"]+)">(.*?)</h2>', body)
    if not heads:
        return ""
    links = "".join(f'<li><a href="#{i}">{re.sub("<[^>]+>", "", t)}</a></li>' for i, t in heads)
    return f'<nav class="toc" aria-label="Sur cette page"><p>Sur cette page</p><ul>{links}</ul></nav>'


def next_doc(path: str) -> str:
    hrefs = [h for h, _ in DOCS]
    i = hrefs.index(path)
    if i + 1 == len(DOCS):
        return ""
    href, label = DOCS[i + 1]
    return f'<p class="next"><a href="{href}">Page suivante : {label}</a></p>'


FOOTER = f"""<footer class="foot"><div class="wrap">
<p class="foot-name">Lingot</p>
<ul>
<li><a href="/docs/">Documentation</a></li>
<li><a href="/poc/">POC et mesures</a></li>
<li><a href="{GITHUB}">Code source</a></li>
<li><a href="{GITHUB}/blob/main/LICENSE">Licence MIT</a></li>
</ul>
<p>Lingot est un premier jet, version 0.0.1. Ce site est du HTML et du CSS, sans JavaScript.</p>
</div></footer>"""


def page(meta: dict, body: str) -> str:
    path = meta["path"]
    section = meta["section"]
    body = render_code(body).replace("{{github}}", GITHUB)
    if section == "docs":
        main = (
            f'<div class="doc">{docs_nav(path)}<article class="prose"><h1>{meta["h1"]}</h1>'
            f"{body}{next_doc(path)}</article>{toc(body)}</div>"
        )
    else:
        main = body
    title = meta["title"]
    return f"""<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{html.escape(meta["description"])}">
<link rel="canonical" href="{ORIGIN}{path}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{html.escape(meta["description"])}">
<meta property="og:url" content="{ORIGIN}{path}">
<meta property="og:type" content="website">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="preload" href="/fonts/alfa-slab-one-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/fira-sans-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/site.css">
</head>
<body class="s-{section}">
<a class="skip" href="#contenu">Aller au contenu</a>
{rail(section)}
<main id="contenu">
{main}
</main>
{FOOTER}
</body>
</html>
"""


def main() -> None:
    if DIST.exists():
        shutil.rmtree(DIST)
    shutil.copytree(ROOT / "static", DIST)
    urls = []
    for src in sorted((ROOT / "pages").glob("*.html")):
        head, body = src.read_text(encoding="utf-8").split("\n---\n", 1)
        meta = dict(line.split(": ", 1) for line in head.splitlines() if line.strip())
        if meta["path"] == "/404.html":
            (DIST / "404.html").write_text(page(meta, body), encoding="utf-8")
            continue
        out = DIST / meta["path"].strip("/") / "index.html"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(page(meta, body), encoding="utf-8")
        urls.append(meta["path"])
    sitemap = "".join(f"<url><loc>{ORIGIN}{u}</loc></url>" for u in sorted(urls))
    (DIST / "sitemap.xml").write_text(
        f'<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{sitemap}</urlset>',
        encoding="utf-8",
    )
    (DIST / "robots.txt").write_text(f"User-agent: *\nAllow: /\nSitemap: {ORIGIN}/sitemap.xml\n", encoding="utf-8")
    print(f"{len(urls)} pages -> {DIST}")


if __name__ == "__main__":
    main()
