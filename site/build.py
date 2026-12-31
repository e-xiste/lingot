#!/usr/bin/env python3
"""Assemble le site lingot.run : `python3 site/build.py` écrit `site/dist/`.

Une page est un fichier de `pages/<langue>/` (anglais à la racine, français sous
`/fr/`) : un en-tête `clé: valeur`, une ligne
`---`, puis du HTML. Les blocs de code s'écrivent entre ``` et sont échappés
et colorés ici. Bibliothèque standard seulement, aucun JavaScript produit.
"""

import html
import json
import re
import sys
from html.parser import HTMLParser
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
    "public authenticated get post status asc desc nulls first last true false array "
    "put case when then operator unscoped schedule every interval scan max function "
    "effect perform retry header download migrate drop rename column batches excluded"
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
        "progress": '<path d="M5 21V4h12l-2.5 4 2.5 4H5"/>',
        "components": '<path d="M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4z"/><path d="M16.5 13v7M13 16.5h7"/>',
        "demos": '<path d="M3 5h18v12H3z"/><path d="M8 21h8M12 17v4"/><path d="m10 8 4 3-4 3z"/>',
        "references": '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 2.7 4.200 5.700 4.200 9s-1.200 6.300-4.200 9c-3-2.700-4.200-5.700-4.200-9S9 5.700 12 3z"/>',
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

LANGS = {
    "en": {
        "prefix": "",
        "rail": [("home", "/", "Home", "home"), ("docs", "/docs/", "Docs", "docs"), ("components", "/components/", "Components", "components"), ("demos", "/demos/", "Demos", "demos"), ("references", "/references/", "References", "references"), ("poc", "/poc/", "POC", "poc"), ("progress", "/progress/", "Progress", "progress")],
        "docs": [
            ("/docs/", "Get started"),
            ("/docs/language/", "The language"),
            ("/docs/interface/", "Interface components"),
            ("/docs/access/", "Access and accounts"),
            ("/docs/data/", "Data and API"),
            ("/docs/runtime/", "Live, operator, jobs"),
            ("/docs/agents/", "Connect an agent"),
            ("/docs/commands/", "Commands and production"),
        ],
        "main_nav": "Main",
        "logo": "Lingot, home",
        "doc_nav": "Documentation",
        "toc": "On this page",
        "next": "Next page: ",
        "skip": "Skip to content",
        "switch": ("fr", "Français", "FR"),
        "foot": ["Documentation", "Components", "Live demos", "References", "POC and measurements", "Progress", "Source code", "MIT license"],
        "foot_note": "Powered by Lingot: this site is a Lingot application, served by the lingot binary as HTML and CSS, with no JavaScript. Lingot is a first draft, version 0.0.1.",
    },
    "fr": {
        "prefix": "/fr",
        "rail": [("home", "/", "Accueil", "home"), ("docs", "/docs/", "Docs", "docs"), ("components", "/components/", "Composants", "components"), ("demos", "/demos/", "Démos", "demos"), ("references", "/references/", "Références", "references"), ("poc", "/poc/", "POC", "poc"), ("progress", "/progress/", "Avancement", "progress")],
        "docs": [
            ("/docs/", "Démarrer"),
            ("/docs/language/", "Le langage"),
            ("/docs/interface/", "Composants d'interface"),
            ("/docs/access/", "Accès et comptes"),
            ("/docs/data/", "Données et API"),
            ("/docs/runtime/", "Direct, opérateur, tâches"),
            ("/docs/agents/", "Brancher un agent"),
            ("/docs/commands/", "Commandes et production"),
        ],
        "main_nav": "Principale",
        "logo": "Lingot, accueil",
        "doc_nav": "Documentation",
        "toc": "Sur cette page",
        "next": "Page suivante : ",
        "skip": "Aller au contenu",
        "switch": ("en", "English", "EN"),
        "foot": ["Documentation", "Composants", "Démos en ligne", "Références", "POC et mesures", "Avancement", "Code source", "Licence MIT"],
        "foot_note": "Propulsé par Lingot : ce site est une application Lingot, servie par le binaire lingot en HTML et CSS, sans JavaScript. Lingot est un premier jet, version 0.0.1.",
    },
}


def rail(lang: str, section: str, path: str) -> str:
    L = LANGS[lang]
    items = []
    for key, href, label, ico in L["rail"]:
        current = ' aria-current="page"' if key == section else ""
        items.append(f'<a href="{L["prefix"]}{href}"{current}>{icon(ico)}<span>{label}</span></a>')
    other, name, short = L["switch"]
    target = LANGS[other]["prefix"] + ("/" if path == "/404.html" else path)
    items.append(
        f'<a class="rail-out rail-lang" href="{target}" hreflang="{other}" lang="{other}" '
        f'aria-label="{name}"><b aria-hidden="true">{short}</b><span>{name}</span></a>'
    )
    items.append(f'<a href="{GITHUB}">{icon("github")}<span>GitHub</span></a>')
    return (
        f'<header class="rail"><a class="rail-logo" href="{L["prefix"]}/" aria-label="{L["logo"]}">'
        f'{LOGO}</a><nav aria-label="{L["main_nav"]}">{"".join(items)}</nav></header>'
    )


def docs_nav(lang: str, path: str) -> str:
    L = LANGS[lang]
    links = "".join(
        f'<li><a href="{L["prefix"]}{href}"{" aria-current=\"page\"" if href == path else ""}>{label}</a></li>'
        for href, label in L["docs"]
    )
    return f'<nav class="docnav" aria-label="{L["doc_nav"]}"><p>{L["doc_nav"]}</p><ul>{links}</ul></nav>'


def toc(lang: str, body: str) -> str:
    heads = re.findall(r'<h2 id="([^"]+)">(.*?)</h2>', body)
    if not heads:
        return ""
    title = LANGS[lang]["toc"]
    links = "".join(f'<li><a href="#{i}">{re.sub("<[^>]+>", "", t)}</a></li>' for i, t in heads)
    return f'<nav class="toc" aria-label="{title}"><p>{title}</p><ul>{links}</ul></nav>'


def next_doc(lang: str, path: str) -> str:
    L = LANGS[lang]
    hrefs = [h for h, _ in L["docs"]]
    i = hrefs.index(path)
    if i + 1 == len(hrefs):
        return ""
    href, label = L["docs"][i + 1]
    return f'<p class="next"><a href="{L["prefix"]}{href}">{L["next"]}{label}</a></p>'


def footer(lang: str) -> str:
    L = LANGS[lang]
    a, k, m, r, b, e, c, d = L["foot"]
    return f"""<footer class="foot"><div class="wrap">
<p class="foot-name">Lingot</p>
<ul>
<li><a href="{L["prefix"]}/docs/">{a}</a></li>
<li><a href="{L["prefix"]}/components/">{k}</a></li>
<li><a href="{L["prefix"]}/demos/">{m}</a></li>
<li><a href="{L["prefix"]}/references/">{r}</a></li>
<li><a href="{L["prefix"]}/poc/">{b}</a></li>
<li><a href="{L["prefix"]}/progress/">{e}</a></li>
<li><a href="{GITHUB}">{c}</a></li>
<li><a href="{GITHUB}/blob/main/LICENSE">{d}</a></li>
</ul>
<p>{L["foot_note"]}</p>
</div></footer>"""


COMPONENTS = ROOT / "components" / "demos.json"
THEME_NAMES = {"aura": "Aura", "lara": "Lara", "material": "Material", "nora": "Nora"}
MODES = {"en": {"light": "light", "dark": "dark"}, "fr": {"light": "clair", "dark": "sombre"}}


FOLD = {"en": "Show the template", "fr": "Voir le gabarit"}


def demo(lang: str, name: str, fold: bool) -> str:
    """Un composant rendu par Lingot (`components-app/generate.py`), puis son gabarit."""
    d = json.loads(COMPONENTS.read_text(encoding="utf-8"))["demos"][lang][name]
    # Les liens d'exemple (`#demo-nom`) visent le cadre de la démonstration, dont l'id est `c-nom`.
    d = {k: v.replace('"#demo-', '"#c-') for k, v in d.items()}
    code = f'```html\n{d["src"]}\n```'
    if fold:
        code = f"<details><summary>{FOLD[lang]}</summary>\n{code}\n</details>"
    return f'<div class="lui demo" id="c-{name}">{d["html"]}</div>\n{code}'


def themes(lang: str) -> str:
    """L'échantillon rendu sous chacun des quatre thèmes, en clair et en sombre."""
    sample = json.loads(COMPONENTS.read_text(encoding="utf-8"))["demos"][lang]["theme"]["html"]
    cells = []
    for theme, title in THEME_NAMES.items():
        for mode, label in MODES[lang].items():
            # Un nom de champ par cadre : les boutons radio des huit cadres ne forment pas un groupe.
            html_ = re.sub(r'name="([a-z]+)"', rf'name="\1-{theme}-{mode}"', sample)
            cells.append(
                f'<figure class="theme-cell"><figcaption>{title} <span>{label}</span></figcaption>'
                f'<div class="lui-t lui-{theme}-{mode} theme-frame">{html_}</div></figure>'
            )
    return f'<div class="themes">{"".join(cells)}</div>'


def components(lang: str, body: str) -> str:
    data = json.loads(COMPONENTS.read_text(encoding="utf-8"))
    body = re.sub(r"\{\{demo ([a-z-]+)( fold)?\}\}", lambda m: demo(lang, m.group(1), bool(m.group(2))), body)
    body = re.sub(r"\{\{demo-src ([a-z-]+)\}\}", lambda m: f'```html\n{data["demos"][lang][m.group(1)]["src"]}\n```', body)
    body = body.replace("{{themes}}", themes(lang))
    body = body.replace("{{lingot-datatable}}", f"```lingot\n{data['lingot']}\n```")
    # Les blocs de code sont échappés par render_code.
    return body.replace("{{check}}", data["check"])


def page(lang: str, meta: dict, body: str) -> str:
    L = LANGS[lang]
    path = meta["path"]
    section = meta["section"]
    if section == "components":
        body = components(lang, body)
    body = render_code(body).replace("{{github}}", GITHUB)
    # Les liens internes d'une page suivent sa langue (le code est déjà échappé).
    body = body.replace('href="/', f'href="{L["prefix"]}/')
    if section == "docs":
        main = (
            f'<div class="doc">{docs_nav(lang, path)}<article class="prose"><h1>{meta["h1"]}</h1>'
            f"{body}{next_doc(lang, path)}</article>{toc(lang, body)}</div>"
        )
    else:
        main = body
    title = meta["title"]
    desc = html.escape(meta["description"])
    if path == "/404.html":
        links = '<meta name="robots" content="noindex">'
    else:
        links = f'<link rel="canonical" href="{ORIGIN}{L["prefix"]}{path}">' + "".join(
            f'\n<link rel="alternate" hreflang="{code}" href="{ORIGIN}{other["prefix"]}{path}">'
            for code, other in LANGS.items()
        ) + f'\n<link rel="alternate" hreflang="x-default" href="{ORIGIN}{path}">'
    extra_css = ""
    if section == "components":
        extra_css = f'\n<link rel="stylesheet" href="{json.loads(COMPONENTS.read_text(encoding="utf-8"))["css"]}">'
    return f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{desc}">
{links}
<meta property="og:title" content="{title}">
<meta property="og:description" content="{desc}">
<meta property="og:url" content="{ORIGIN}{L["prefix"]}{path}">
<meta property="og:type" content="website">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="preload" href="/fonts/alfa-slab-one-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/fira-sans-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/site.css">{extra_css}
</head>
<body class="s-{section}">
<a class="skip" href="#content">{L["skip"]}</a>
{rail(lang, section, path)}
<main id="content">
{main}
</main>
{footer(lang)}
</body>
</html>
"""


VOID = {"meta", "link", "br", "img", "hr", "input", "path", "rect", "circle", "line", "polyline", "source"}


class Balance(HTMLParser):
    """Contrôle qu'une page rendue ouvre et ferme ses balises dans l'ordre."""

    def __init__(self) -> None:
        super().__init__(convert_charrefs=False)
        self.stack: list[str] = []
        self.faults: list[str] = []

    def handle_starttag(self, tag, attrs):
        if tag not in VOID:
            self.stack.append(tag)

    def handle_endtag(self, tag):
        if tag in VOID:
            return
        if not self.stack or self.stack[-1] != tag:
            line, _ = self.getpos()
            self.faults.append(f"line {line}: </{tag}> closes <{self.stack[-1] if self.stack else 'nothing'}>")
            if tag in self.stack:
                while self.stack and self.stack.pop() != tag:
                    pass
        else:
            self.stack.pop()

    def handle_data(self, data):
        # Un chevron nu dans le texte trahit une balise coupée.
        if "<" in data or data.strip() == ">":
            line, _ = self.getpos()
            self.faults.append(f"line {line}: stray `{data.strip()[:20]}`")


def checked(rendered: str, src: Path) -> str:
    """Refuse de publier une page mal formée : une insertion ratée s'est déjà vue en ligne."""
    b = Balance()
    b.feed(rendered)
    b.close()
    faults = b.faults + [f"<{t}> never closed" for t in b.stack]
    if faults:
        sys.exit(f"{src}: malformed HTML\n  " + "\n  ".join(faults[:8]))
    return rendered


def llms(metas: dict) -> str:
    """`/llms.txt` (llmstxt.org) : ce qu'est Lingot et où lire, pour un agent."""
    en = {path: meta for (lang, path), meta in metas.items() if lang == "en"}

    def item(path: str, label: str) -> str:
        return f"- [{label}]({ORIGIN}{path}): {en[path]['description']}"

    docs = "\n".join(item(href, label) for href, label in LANGS["en"]["docs"])
    # Une page par démo comparée à sa jumelle Symfony (`site/compare.py`), sous /demos/<démo>/.
    versus = "\n".join(
        item(path, en[path]["title"]) for path in sorted(en) if path.startswith("/demos/") and path != "/demos/"
    )
    return f"""# Lingot

> Lingot is a fullstack web framework whose source is written by AI agents and compiled into a single Rust binary. An application is SQL for the data (tables, views, actions, access rules) and HTML for the pages; `lingot check` refuses anything outside the language, with an error code, a position and a proposed fix. Version 0.0.1, a first draft: the language will still change before v1.

The binary serves the application (HTTP, redb storage, no JavaScript written by the application) and also ships an MCP server that teaches the language to an agent. The site is in English at the root and in French under /fr/.

## Docs

{docs}

## Components

- [Components catalog]({ORIGIN}/components/): {en['/components/']['description']}
- [Interface components reference]({ORIGIN}/docs/interface/): the `[ui]` section, every component and its options, checked rules and error codes, JavaScript modules, themes, sorting and pagination, icons.
- [Live showcase](https://ui.lingot.run/): the `examples/ui` application, with its JavaScript modules.

## MCP server

The binary speaks MCP over standard input and output: `lingot mcp`. With Claude Code: `claude mcp add lingot -- /path/to/lingot mcp`. With another client, declare a local server with the command `lingot` and the argument `mcp`. It serves the core of the language (`lingot://spec`, read first: its index names the resource to read for each topic), references by topic (`lingot://ref/<topic>`), a complete example (`lingot://exemples/notes`), recipes (`lingot://recettes/<topic>`, `interface`, `interface-riche`, `icones` and `tableau` for the components) and one sheet per error code (`lingot://erreurs/<code>`), and the tools `lingot_check`, `lingot_explain`, `lingot_access` and `lingot_dev`. Resources are written in French; compiler messages are in English.

- [Connect an agent]({ORIGIN}/docs/agents/): {en['/docs/agents/']['description']}

## Optional

- [Live demos]({ORIGIN}/demos/): {en['/demos/']['description']}
{versus}
- [References]({ORIGIN}/references/): {en['/references/']['description']}
- [POC]({ORIGIN}/poc/): {en['/poc/']['description']}
- [Progress]({ORIGIN}/progress/): {en['/progress/']['description']}
- [Source code]({GITHUB}): MIT license.
- [Documentation in French]({ORIGIN}/fr/docs/)
"""


def main() -> None:
    if DIST.exists():
        shutil.rmtree(DIST)
    shutil.copytree(ROOT / "static", DIST)
    urls, metas = [], {}
    for lang, L in LANGS.items():
        for src in sorted((ROOT / "pages" / lang).glob("*.html")):
            head, body = src.read_text(encoding="utf-8").split("\n---\n", 1)
            meta = dict(line.split(": ", 1) for line in head.splitlines() if line.strip())
            metas[(lang, meta["path"])] = meta
            if meta["path"] == "/404.html":
                (DIST / "404.html").write_text(checked(page(lang, meta, body), src), encoding="utf-8")
                continue
            out = DIST / (L["prefix"] + meta["path"]).strip("/") / "index.html"
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_text(checked(page(lang, meta, body), src), encoding="utf-8")
            urls.append(L["prefix"] + meta["path"])
    sitemap = "".join(f"<url><loc>{ORIGIN}{u}</loc></url>" for u in sorted(urls))
    (DIST / "sitemap.xml").write_text(
        f'<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{sitemap}</urlset>',
        encoding="utf-8",
    )
    (DIST / "llms.txt").write_text(llms(metas), encoding="utf-8")
    (DIST / "robots.txt").write_text(f"User-agent: *\nAllow: /\nSitemap: {ORIGIN}/sitemap.xml\n", encoding="utf-8")
    print(f"{len(urls)} pages -> {DIST}")


if __name__ == "__main__":
    main()
