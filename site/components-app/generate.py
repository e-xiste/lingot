#!/usr/bin/env python3
"""Relève le catalogue des composants pour le site : `python3 site/components-app/generate.py`.

Sert l'application `app/` avec le binaire `target/release/lingot` (deux fois :
thèmes en clair, puis en sombre), et écrit :

- `site/static/components.<empreinte>.css` : la feuille que Lingot produit pour
  ces gabarits, bornée à `.lui` par `@scope` (rien ne déborde sur le site),
  avec les variables des quatre thèmes en clair et en sombre ;
- `site/components/demos.json` : pour chaque langue et chaque démonstration,
  le HTML rendu par Lingot et le gabarit source.

Le site se construit ensuite sans le binaire (`site/build.py` lit ces deux
fichiers). Bibliothèque standard seulement. Port 8115, ou `LINGOT_SITE_PORT`
(10 décembre 2026 : un agent tenu à d'autres ports le choisit).
"""

import hashlib
import http.cookiejar
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
SITE = HERE.parent
REPO = SITE.parent
LINGOT = REPO / "target" / "release" / "lingot"
PORT = int(os.environ.get("LINGOT_SITE_PORT", "8115"))
BASE = f"http://127.0.0.1:{PORT}"
THEMES = ("aura", "lara", "material", "nora")
LANGS = {"fr": ("/fr", "/fr/erreur", "fr.html", "erreur.html"), "en": ("/en", "/en/error", "en.html", "error.html")}
SCOPE = ".lui"


# --- Serveur -----------------------------------------------------------------


def opener() -> urllib.request.OpenerDirector:
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))


def get(op, path: str, data: dict | None = None) -> str:
    body = urllib.parse.urlencode(data).encode() if data is not None else None
    with op.open(BASE + path, data=body, timeout=10) as r:
        return r.read().decode("utf-8")


class Server:
    """`lingot serve` d'une copie de l'application, arrêté par son PID."""

    def __init__(self, source: str, dark: str) -> None:
        self.dir = Path(tempfile.mkdtemp(prefix="lingot-components-"))
        app = self.dir / "app"
        shutil.copytree(HERE / source, app)
        toml = (app / "lingot.toml").read_text(encoding="utf-8")
        toml = toml.replace('dark = "light"', f'dark = "{dark}"')
        if source == "themes":
            toml = toml.replace('theme = "aura"', 'theme = "aura"\nthemes = "lara material nora"')
        toml = re.sub(r"port = \d+", f"port = {PORT}", toml)
        toml = re.sub(r'path = "data/[a-z]+\.redb"', f'path = "{self.dir / "data.redb"}"', toml)
        (app / "lingot.toml").write_text(toml, encoding="utf-8")
        self.app = app
        check = subprocess.run([LINGOT, "check", app], capture_output=True, text=True)
        if check.returncode:
            sys.exit(check.stdout + check.stderr)
        self.report = check.stdout.strip()
        if source == "app":
            subprocess.run([LINGOT, "import", app, "--dir", HERE / "seed"], check=True, capture_output=True)

    def __enter__(self) -> "Server":
        self.proc = subprocess.Popen([LINGOT, "serve", self.app], cwd=self.dir, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline = time.monotonic() + 20
        while True:
            try:
                get(opener(), "/fr")
                return self
            except OSError:
                if time.monotonic() > deadline or self.proc.poll() is not None:
                    sys.exit("lingot serve did not start")
                time.sleep(0.1)

    def __exit__(self, *exc) -> None:
        self.proc.terminate()
        self.proc.wait(timeout=10)
        shutil.rmtree(self.dir, ignore_errors=True)


def sheet(op, theme: str) -> str:
    get(op, f"/_lingot/theme/{theme}?then=/fr")
    page = get(op, "/fr")
    href = re.search(r'<link rel="stylesheet" href="(/_lingot/ui/[0-9a-f]+\.css)">', page).group(1)
    return get(op, href)


# --- CSS ---------------------------------------------------------------------


def blocks(css: str) -> list[tuple[str, str | None]]:
    """Découpe un niveau de CSS en (prélude, corps) ; corps None pour `@x ...;`."""
    out, i, n = [], 0, len(css)
    while i < n:
        start, depth, quote = i, 0, None
        while i < n:
            c = css[i]
            if quote:
                if c == "\\":
                    i += 1
                elif c == quote:
                    quote = None
            elif c in "\"'":
                quote = c
            elif css.startswith("/*", i):
                i = css.index("*/", i) + 1
            elif c == ";" and depth == 0:
                out.append((css[start:i].strip(), None))
                i += 1
                break
            elif c == "{":
                if depth == 0:
                    head = i
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    out.append((css[start:head].strip(), css[head + 1 : i]))
                    i += 1
                    break
            i += 1
        else:
            if css[start:].strip():
                out.append((css[start:].strip(), None))
    return out


def split_selectors(prelude: str) -> list[str]:
    parts, depth, cur = [], 0, ""
    for c in prelude:
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        if c == "," and depth == 0:
            parts.append(cur)
            cur = ""
        else:
            cur += c
    return [p.strip() for p in parts + [cur]]


ROOTS = {"html", ":host", "body", ":root"}
HOISTED = ("@keyframes", "@font-face", "@property")


def flatten(css: str, path: tuple = ()) -> list[tuple]:
    """Les règles d'une feuille, dans l'ordre : (chemin d'at-règles, prélude, corps)."""
    items = []
    for prelude, inner in blocks(css):
        if inner is None:
            items.append((path, prelude, None))
        elif prelude.startswith("@") and not prelude.startswith(HOISTED):
            items.extend(flatten(inner, path + (prelude,)))
        else:
            items.append((path, prelude, inner))
    return items


def selector(prelude: str) -> str:
    """Un sélecteur de la racine du document devient la racine du cadre."""
    sels = []
    for s in split_selectors(prelude):
        s = ":scope" if s in ROOTS else s
        if s not in sels:
            sels.append(s)
    return ",".join(sels)


def emit(entries: list[tuple]) -> tuple[str, list[str]]:
    """(chemin, portée, prélude, corps) consécutifs -> CSS, at-règles sorties."""
    out, hoisted, i = [], [], 0
    while i < len(entries):
        path, scope, prelude, body = entries[i]
        if body is None:
            if path:
                sys.exit(f"statement inside {path}: {prelude}")
            out.append(prelude + ";")
            i += 1
            continue
        if prelude.startswith(HOISTED):
            hoisted.append(f"{prelude}{{{body}}}")
            i += 1
            continue
        group = []
        while i < len(entries) and entries[i][:2] == (path, scope) and entries[i][3] is not None and not entries[i][2].startswith(HOISTED):
            group.append(f"{selector(entries[i][2])}{{{entries[i][3]}}}")
            i += 1
        # La portée se place sous la couche, au-dessus des @media et @supports.
        css = "".join(group)
        for p in reversed(path[1:] if path and path[0].startswith("@layer") else path):
            css = f"{p}{{{css}}}"
        css = f"@scope ({scope}){{{css}}}"
        if path and path[0].startswith("@layer"):
            css = f"{path[0]}{{{css}}}"
        out.append(css)
    return "".join(out), hoisted


def split_sheet(css: str) -> tuple[str, str, str]:
    """(mention, variables de `:root`, règles) d'une feuille de Lingot."""
    m = re.match(r"(/\*!.*?\*/)", css, re.S)
    notice = m.group(1) if m else ""
    rest = css[len(notice) :]
    variables, rules = [], []
    for prelude, inner in blocks(rest):
        if prelude == ":root" and inner is not None:
            variables.append(inner)
        else:
            rules.append(prelude + (";" if inner is None else f"{{{inner}}}"))
    if len(variables) != 1:
        sys.exit(f"expected one :root block, found {len(variables)}")
    return notice, variables[0], "".join(rules)


def build_css(main: str, themes: dict[tuple[str, str], str]) -> str:
    """La feuille du catalogue : démonstrations sous `.lui` (Aura, clair), puis
    les huit feuilles de l'échantillon des thèmes, chacune sous
    `.lui-<thème>-<mode>` ; ce qu'elles ont en commun, une fois, sous `.lui-t`."""
    notice, main_vars, main_rules = split_sheet(main)
    entries = [(path, SCOPE, prelude, body) for path, prelude, body in flatten(main_rules)]
    parts = {key: split_sheet(css) for key, css in themes.items()}
    flat = {key: flatten(p[2]) for key, p in parts.items()}
    first = next(iter(flat.values()))
    for key, items in flat.items():
        if [(a, b) for a, b, _ in items] != [(a, b) for a, b, _ in first]:
            sys.exit(f"the rules of {key} are not those of the other themes, in the same order")
    for n, item in enumerate(first):
        path, prelude, body = item
        if path == () and body is None:
            continue  # `@layer theme,base,components,utilities;` : déjà écrit
        if all(items[n][2] == body for items in flat.values()):
            entries.append((path, ".lui-t", prelude, body))
        else:
            entries.extend((path, f".lui-{t}-{m}", prelude, items[n][2]) for (t, m), items in flat.items())
    rules, hoisted = emit(entries)
    seen = {}
    for h in hoisted:
        name = h.split("{", 1)[0]
        if seen.setdefault(name, h) != h:
            sys.exit(f"{name} differs between sheets")
    out = [notice, "/* Feuille de Lingot bornée par @scope au cadre des démonstrations ; site/components-app/generate.py. */"]
    out.append(rules)
    out.append(f"{SCOPE}{{{main_vars}}}")
    out.extend(f".lui-{t}-{m}{{{p[1]}}}" for (t, m), p in parts.items())
    out.append("".join(seen.values()))
    out.append((HERE / "catalogue.css").read_text(encoding="utf-8").strip())
    return "\n".join(out) + "\n"


# --- Démonstrations ----------------------------------------------------------

SECTION = re.compile(r'<section id="demo-([a-z-]+)">\n?(.*?)\n?</section>', re.S)


def rewrite(name: str, html: str, page: str) -> str:
    """Rend un fragment servable par le site statique : liens et formulaires."""
    # Tri, pages et autres adresses de l'application : l'ancre de la démonstration
    # (un site statique ne trie pas ; la vitrine en ligne le fait).
    html = re.sub(r'href="/(?!docs/)[^"]*"', f'href="#c-{name}"', html)
    # Formulaire d'action : ni jeton, ni envoi vers une route absente.
    html = re.sub(r'<input type="hidden" name="_(?:csrf|back|form)" value="[^"]*">', "", html)
    html = re.sub(r'<form method="post" action="/_action/[a-z_]+"', f'<form action="#c-{name}"', html)
    return html


def demos(op, lang: str) -> dict:
    page, error_page, tpl, error_tpl = LANGS[lang]
    rendered = dict(SECTION.findall(get(op, page)))
    # Le champ refusé : envoyer la page d'erreur avec une adresse sans @.
    form = get(op, error_page)
    fields = dict(re.findall(r'<input type="hidden" name="(_[a-z]+)" value="([^"]*)">', form))
    fields["email"] = "ada.example.org"
    rendered.update(SECTION.findall(get(op, "/_action/sign_up", fields)))
    sources = {}
    for name in (tpl, error_tpl):
        sources.update(SECTION.findall((HERE / "app" / "templates" / name).read_text(encoding="utf-8")))
    if rendered.keys() != sources.keys():
        sys.exit(f"{lang}: rendered {sorted(rendered)} != sources {sorted(sources)}")
    return {n: {"html": rewrite(n, rendered[n], page), "src": sources[n]} for n in sources}


def lingot_source() -> str:
    """La vue et la page du tableau, telles qu'elles compilent."""
    views = (HERE / "app" / "views.lingot").read_text(encoding="utf-8")
    pages = (HERE / "app" / "pages.lingot").read_text(encoding="utf-8")
    view = re.search(r"view languages_list.*?policy languages_list: public;", views, re.S).group(0)
    page = re.search(r'page "/en".*?;', pages, re.S).group(0)
    return f"{view}\n\n{page}"


def main() -> None:
    if not LINGOT.exists():
        sys.exit(f"{LINGOT} is missing: cargo build --release")
    with Server("app", "light") as srv:
        report = srv.report
        main_css = get(opener(), re.search(r'href="(/_lingot/ui/[0-9a-f]+\.css)"', get(opener(), "/fr")).group(1))
        out = {lang: demos(opener(), lang) for lang in LANGS}
    themes, samples = {}, {}
    for mode in ("light", "dark"):
        with Server("themes", mode) as srv:
            op = opener()
            for theme in THEMES:
                themes[(theme, mode)] = sheet(op, theme)
            for lang in LANGS:
                page = get(opener(), f"/{lang}")
                samples[lang] = dict(SECTION.findall(page))["theme"]
    css = build_css(main_css, themes)
    digest = hashlib.sha256(css.encode()).hexdigest()[:10]
    for old in (SITE / "static").glob("components.*.css"):
        old.unlink()
    name = f"components.{digest}.css"
    (SITE / "static" / name).write_text(css, encoding="utf-8")
    for lang in LANGS:
        src = dict(SECTION.findall((HERE / "themes" / "templates" / f"{lang}.html").read_text(encoding="utf-8")))
        out[lang]["theme"] = {"html": samples[lang], "src": src["theme"]}
    dest = SITE / "components"
    dest.mkdir(exist_ok=True)
    data = {"css": f"/{name}", "check": report, "lingot": lingot_source(), "demos": out}
    (dest / "demos.json").write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(report)
    print(f"{name}: {len(css.encode())} bytes; {len(out['fr'])} demos per language")


if __name__ == "__main__":
    main()
