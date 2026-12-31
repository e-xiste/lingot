#!/usr/bin/env python3
"""Convertit le site statique lingot.run (`site/`) en application Lingot.

    python3 examples/lingot-run/tools/import.py

Lit `site/pages/{en,fr}/*.html`, `site/components/demos.json` et
`site/static/`, et réécrit les fichiers produits de `examples/lingot-run/app/` :
`pages.lingot`, `templates/`, `messages/`, `static/` et `public/`.
`lingot.toml` est écrit à la main et n'est pas touché, sauf pour y lire
`[seo] origin`.

Une page existe en deux langues sous le même `path` ; l'application Lingot
la déclare une fois (`[i18n] path = true`). Depuis le rapport n° 52 (B6),
chaque page a un gabarit par langue, `docs-language.en.html` et
`docs-language.fr.html`, rédigés en dur : Lingot rend celui de la langue de
la requête et vérifie que les deux ont les mêmes liens. Le texte n'y passe
que par l'échappement de `{` (`&#123;`) ; un bloc ``` devient
`{{#code <langue>}} ... {{/code}}`.

Seule une page dont les deux versions n'ont pas les mêmes liens garde
l'ancienne conversion : les deux versions alignées balise par balise en un
seul gabarit,

- un texte devient un message (`{{t 'cle'}}`), même texte dans les deux
  langues s'il ne se traduit pas : une application à deux langues n'a aucun
  texte écrit en dur (E0516) ;
- `<`, `{` et `}` restent hors des messages (`&lt;`, `&#123;`, `&#125;`) :
  un message n'a ni balise ni accolade ;
- un bloc ``` devient `{{#code <langue>}} ... {{/code}}` ;
- là où les deux langues diffèrent autrement que par le texte (une ancre,
  un lien, une structure), les deux versions sont gardées dans
  `{{#if request.lang == 'fr'}} ... {{else}} ... {{/if}}`.

Le gabarit commun (rail, pied de page) est produit depuis les tables de
`site/build.py`, importé tel quel : les libellés ne divergent pas.
Bibliothèque standard seulement.
"""

import html
import re
import shutil
import tempfile
import sys
import tomllib
from difflib import SequenceMatcher
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
APP = ROOT / "app"
REPO = ROOT.parents[1]
SITE = REPO / "site"
sys.path.insert(0, str(SITE))
import build  # noqa: E402  (site/build.py : LANGS, icon, LOGO, components, llms)

LANGS = ("en", "fr")  # la première à la racine, comme sur lingot.run
CACHE = "1 hour"
FONTS = sorted(p.name for p in (SITE / "static" / "fonts").glob("*.woff2"))

# Attributs lus par une personne (E0516) : `TEXT_ATTRS` de
# `crates/lingot-syntax/src/template.rs`.
TEXT_ATTRS = {
    "abbr", "alt", "title", "placeholder", "label", "aria-label", "data-calendar-label",
    "aria-description", "aria-placeholder", "aria-roledescription", "aria-valuetext",
    "aria-braillelabel", "aria-brailleroledescription",
}
URL_ATTRS = {
    "href", "src", "action", "formaction", "poster", "cite", "data", "xlink:href", "ping",
    "srcset", "imagesrcset", "background", "manifest", "codebase", "longdesc", "usemap",
}
VOID = set(build.VOID) | {"wbr", "area", "col", "embed", "param", "track"}
FENCE = re.compile(r"(?ms)^```([a-z]*)\n(.*?)\n```$")
TOKEN = re.compile(r"<!--.*?-->|<(?:[^>\"']|\"[^\"]*\"|'[^']*')*>|[^<]+", re.S)
ATTR = re.compile(r"""([^\s"'=<>/]+)(?:\s*=\s*("[^"]*"|'[^']*'|[^\s"'=<>`]+))?""")
WS = " \t\n\r\f"
MAX_MSG = 1800
# Langages admis par `{{#code}}` ; `text` pour les autres.
CODE_LANGS = {"lingot", "html", "sh", "toml", "json", "css", "text"}


def letters(s: str) -> bool:
    return any(c.isalpha() for c in s)


# ---------------------------------------------------------------- catalogues


class Catalog:
    """Les messages des deux langues, une clé par couple de textes."""

    def __init__(self) -> None:
        self.keys: dict[tuple[str, str], str] = {}
        self.msgs: dict[str, tuple[str, str]] = {}
        self.count: dict[str, int] = {}

    def named(self, key: str, en: str, fr: str) -> str:
        self.msgs[key] = (en, fr)
        self.keys.setdefault((en, fr), key)
        return key

    def key(self, scope: str, en: str, fr: str) -> str:
        found = self.keys.get((en, fr))
        if found:
            return found
        n = self.count.get(scope, 0) + 1
        self.count[scope] = n
        return self.named(f"{scope}.t{n}", en, fr)

    def write(self, folder: Path) -> None:
        folder.mkdir(parents=True, exist_ok=True)
        for i, lang in enumerate(LANGS):
            lines = ["# Produit par examples/lingot-run/tools/import.py depuis site/pages : ne pas modifier."]
            for k in sorted(self.msgs):
                v = self.msgs[k][i].replace("\\", "\\\\").replace('"', '\\"')
                lines.append(f'{k} = "{v}"')
            (folder / f"{lang}.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")


CAT = Catalog()


def t(key: str) -> str:
    return "{{t '" + key + "'}}"


# ---------------------------------------------------------------- jetons


class Tok:
    """Un jeton du HTML : balise (`tag`), texte (`text`), commentaire, ou bloc
    de code remplacé (`fence`)."""

    def __init__(self, raw: str) -> None:
        self.raw = raw
        self.kind = "text"
        self.name = ""
        self.end = False
        self.void = False
        self.fence = -1
        if raw.startswith("<!--"):
            self.kind = "comment"
        elif raw.startswith("<"):
            self.kind = "tag"
            m = re.match(r"</?([A-Za-z][A-Za-z0-9-]*)", raw)
            self.name = m.group(1).lower() if m else ""
            self.end = raw.startswith("</")
            self.void = not self.end and (self.name in VOID or raw.endswith("/>"))
            f = re.match(r'<pre data-fence="(\d+)">', raw)
            if f:
                self.kind = "fence"
                self.fence = int(f.group(1))

    def sig(self) -> str:
        if self.kind == "tag":
            return ("/" if self.end else "") + self.name
        return self.kind


def tokens(src: str) -> list[Tok]:
    out = [Tok(m.group()) for m in TOKEN.finditer(src)]
    # `<pre data-fence>` et sa fermeture forment un seul jeton.
    merged: list[Tok] = []
    skip = False
    for tk in out:
        if skip:
            skip = False
            continue
        merged.append(tk)
        if tk.kind == "fence":
            skip = True
    return merged


def attrs(raw: str) -> tuple[str, list[tuple[str, str | None]], bool]:
    m = re.match(r"<([A-Za-z][A-Za-z0-9-]*)", raw)
    name = m.group(1)
    body = raw[m.end() : -1]
    closing = body.rstrip().endswith("/")
    if closing:
        body = body.rstrip()[:-1]
    out = []
    for a in ATTR.finditer(body):
        v = a.group(2)
        if v is not None and v[0] in "\"'":
            v = v[1:-1]
        out.append((a.group(1), v))
    return name, out, closing


# ---------------------------------------------------------------- textes


def pieces(raw: str, pre: bool = False) -> list[tuple[str, str]]:
    """Découpe un texte HTML en (genre, valeur) : `ws` (espaces), `lit`
    (sans lettre, écrit tel quel), `sep` (`<`, `{`, `}`, et le saut de ligne
    dans un `<pre>`), `msg` (un message, sur une ligne)."""
    text = html.unescape(raw)
    out: list[tuple[str, str]] = []
    for part in re.split(r"([<{}\n])" if pre else r"([<{}])", text):
        if part == "\n":
            out.append(("ws", part))
            continue
        if part in ("<", "{", "}"):
            out.append(("sep", part))
            continue
        if not part:
            continue
        core = part.strip(WS)
        lead = part[: len(part) - len(part.lstrip(WS))]
        trail = part[len(part.rstrip(WS)) :] if core else ""
        if lead:
            out.append(("ws", lead))
        if core:
            core = re.sub(r"[ \t\r\f]*\n[ \t\r\n\f]*", " ", core).replace("\t", " ")
            if not letters(core):
                out.append(("lit", core))
            else:
                # Un message tient en 2 000 caractères : coupé aux espaces.
                while len(core) > MAX_MSG:
                    cut = core.rfind(" ", 0, MAX_MSG)
                    out.append(("msg", core[:cut]))
                    out.append(("ws", " "))
                    core = core[cut + 1 :]
                out.append(("msg", core))
        if trail:
            out.append(("ws", trail))
    return out


SEP = {"<": "&lt;", "{": "&#123;", "}": "&#125;"}


def lit(s: str) -> str:
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("{", "&#123;").replace("}", "&#125;")


def text_out(scope: str, en: str, fr: str, pre: bool = False) -> str:
    """Un texte entre deux balises, dans les deux langues."""
    if en == fr and not letters(html.unescape(en)) and "{" not in en:
        return en
    a, b = pieces(en, pre), pieces(fr, pre)
    shape = lambda ps: [(k, v if k in ("sep", "ws", "lit") else "") for k, v in ps]  # noqa: E731
    if shape(a) == shape(b):
        out = []
        for (k, va), (_, vb) in zip(a, b):
            if k == "msg":
                out.append(t(CAT.key(scope, va, vb)))
            elif k == "sep":
                out.append(SEP[va])
            elif k == "lit":
                out.append(lit(va))
            else:
                out.append(va)
        return "".join(out)
    return branch(text_out(scope, fr, fr, pre), text_out(scope, en, en, pre))


def branch(fr: str, en: str) -> str:
    if fr == en:
        return en
    return "{{#if request.lang == 'fr'}}" + fr + "{{else}}" + en + "{{/if}}"


# ---------------------------------------------------------------- balises


def tag_out(scope: str, ta: Tok, tb: Tok) -> str | None:
    """Une balise ouvrante dans les deux langues ; `None` si elles diffèrent
    par une adresse ou par leurs attributs : l'élément est alors doublé."""
    if ta.end:
        return ta.raw
    na, aa, closing = attrs(ta.raw)
    _, ab, _ = attrs(tb.raw)
    if [x[0] for x in aa] != [x[0] for x in ab]:
        return None
    changed = False
    parts = []
    for (k, va), (_, vb) in zip(aa, ab):
        if va is None:
            parts.append(f" {k}")
            continue
        da, db = html.unescape(va), html.unescape(vb)
        text_attr = k in TEXT_ATTRS or (ta.name == "input" and k == "value")
        if text_attr and (letters(da) or letters(db)):
            if any(c in da + db for c in "<{}"):
                return None
            parts.append(f' {k}="{t(CAT.key(scope, da, db))}"')
            changed = True
        elif va == vb:
            parts.append(f' {k}="{va}"')
        elif k in URL_ATTRS or k.startswith("on") or k == "style":
            return None
        else:
            if any(c in da + db for c in "<{}"):
                return None
            parts.append(f' {k}="{t(CAT.key(scope, da, db))}"')
            changed = True
    if not changed and ta.raw == tb.raw:
        return ta.raw
    return f"<{na}{''.join(parts)}{' /' if closing else ''}>"


def match_end(toks: list[Tok], i: int) -> int:
    """L'indice de la balise qui ferme celle de `i`."""
    name, depth = toks[i].name, 0
    for j in range(i, len(toks)):
        tk = toks[j]
        if tk.kind != "tag" or tk.name != name or tk.void:
            continue
        depth += -1 if tk.end else 1
        if depth == 0:
            return j
    raise ValueError(f"<{name}> never closed")


class Page:
    """La conversion d'un couple de pages."""

    def __init__(self, scope: str, codes: dict[str, list[tuple[str, str]]]) -> None:
        self.scope = scope
        self.codes = codes

    def code(self, lang: str, idx: int) -> str:
        cl, body = self.codes[lang][idx]
        return "{{#code " + cl + "}}\n" + body + "\n{{/code}}"

    def solo(self, lang: str, toks: list[Tok]) -> str:
        return self.pair(toks, toks, lang, lang)

    def pair(self, a: list[Tok], b: list[Tok], la: str = "en", lb: str = "fr") -> str:
        """`a` (anglais) et `b` (français) ont les mêmes balises, à leur texte
        près ; un texte peut manquer d'un côté."""
        out: list[str] = []
        i = j = 0
        self.pre = 0
        while i < len(a) or j < len(b):
            ta = a[i] if i < len(a) else None
            tb = b[j] if j < len(b) else None
            # Textes : ceux qui précèdent la prochaine balise de chaque côté.
            if (ta and ta.kind == "text") or (tb and tb.kind == "text"):
                xa = ta.raw if ta and ta.kind == "text" else ""
                xb = tb.raw if tb and tb.kind == "text" else ""
                i += bool(ta and ta.kind == "text")
                j += bool(tb and tb.kind == "text")
                out.append(self.text(xa, xb, la, lb))
                continue
            assert ta and tb and ta.sig() == tb.sig(), (self.scope, ta and ta.raw, tb and tb.raw)
            if ta.kind == "comment":
                out.append(ta.raw)
            elif ta.kind == "fence":
                ca, cb = self.code(la, ta.fence), self.code(lb, tb.fence)
                out.append(ca if ca == cb else self.split(cb, ca, la, lb))
            else:
                done = tag_out(self.scope, ta, tb)
                if done is None:
                    ea = i if ta.void else match_end(a, i)
                    eb = j if tb.void else match_end(b, j)
                    out.append(self.split(self.solo(lb, b[j : eb + 1]), self.solo(la, a[i : ea + 1]), la, lb))
                    i, j = ea + 1, eb + 1
                    continue
                out.append(done)
                if ta.name == "pre" and not ta.void:
                    self.pre += -1 if ta.end else 1
            i += 1
            j += 1
        return "".join(out)

    def text(self, xa: str, xb: str, la: str, lb: str) -> str:
        pre = self.pre > 0
        if la == lb:
            return text_out(self.scope, xa, xa, pre)
        return text_out(self.scope, xa, xb, pre)

    @staticmethod
    def split(fr: str, en: str, la: str, lb: str) -> str:
        if la == lb:
            return en
        return branch(fr, en)


def items(toks: list[Tok]) -> list[list[Tok]]:
    """Les nœuds de premier niveau : un élément entier, un texte, un bloc."""
    out, i = [], 0
    while i < len(toks):
        tk = toks[i]
        if tk.kind == "tag" and not tk.end and not tk.void:
            e = match_end(toks, i)
            out.append(toks[i : e + 1])
            i = e + 1
        else:
            out.append([tk])
            i += 1
    return out


def sig(item: list[Tok]) -> tuple[str, ...]:
    return tuple(tk.sig() for tk in item if tk.kind != "text" or tk.raw.strip(WS))


def convert(scope: str, en: str, fr: str, codes: dict[str, list[tuple[str, str]]]) -> str:
    """Le gabarit commun des deux versions d'un fragment HTML."""
    page = Page(scope, codes)
    ia, ib = items(tokens(en)), items(tokens(fr))
    out = []
    sm = SequenceMatcher(None, [sig(x) for x in ia], [sig(x) for x in ib], autojunk=False)
    for op, a0, a1, b0, b1 in sm.get_opcodes():
        if op == "equal":
            for x, y in zip(ia[a0:a1], ib[b0:b1]):
                out.append(page.pair(x, y))
        else:
            en_part = "".join(page.solo("en", x) for x in ia[a0:a1])
            fr_part = "".join(page.solo("fr", y) for y in ib[b0:b1])
            out.append(branch(fr_part, en_part))
    return "".join(out)


# ---------------------------------------------------------------- pages


def read(lang: str, src: Path) -> tuple[dict, str]:
    head, body = src.read_text(encoding="utf-8").split("\n---\n", 1)
    meta = dict(line.split(": ", 1) for line in head.splitlines() if line.strip())
    return meta, body


def fences(body: str) -> tuple[str, list[tuple[str, str]]]:
    codes: list[tuple[str, str]] = []

    def keep(m: re.Match) -> str:
        cl = m.group(1) or "text"
        codes.append((cl if cl in CODE_LANGS else "text", m.group(2)))
        return f'<pre data-fence="{len(codes) - 1}"></pre>'

    return FENCE.sub(keep, body), codes


def docs_nav(lang: str, path: str) -> str:
    L = build.LANGS[lang]
    links = "".join(
        f'<li><a href="{href}"{" aria-current=\"page\"" if href == path else ""}>{label}</a></li>'
        for href, label in L["docs"]
    )
    return f'<nav class="docnav" aria-label="{L["doc_nav"]}"><p>{L["doc_nav"]}</p><ul>{links}</ul></nav>'


def next_doc(lang: str, path: str) -> str:
    L = build.LANGS[lang]
    hrefs = [h for h, _ in L["docs"]]
    i = hrefs.index(path)
    if i + 1 == len(hrefs):
        return ""
    href, label = L["docs"][i + 1]
    return f'<p class="next"><a href="{href}">{L["next"]}{label}</a></p>'


def main_html(lang: str, meta: dict, body: str) -> str:
    """Le contenu de `<main>`, comme `build.page`, sans le préfixe de langue
    des liens (Lingot le pose) et sans colorer le code (Lingot le fait)."""
    if meta["section"] == "components":
        body = build.components(lang, body)
        # Le HTML des démos est celui que Lingot a rendu : il porte les
        # attributs que Lingot ajoute aux boutons à commande, qu'un gabarit
        # n'écrit pas (E0501). Lingot les remet.
        body = re.sub(
            r"<button\b[^>]*\bcommand=[^>]*>",
            lambda m: re.sub(r' popovertarget(?:action)?="[^"]*"', "", m.group()),
            body,
        )
        # Les textes d'un module (barre Markdown, sélecteurs) que Lingot a
        # laissés sur l'élément rendu : sans `ui`, il les refuse (E0517), et
        # la page du catalogue n'en charge pas le module. Dans les vraies
        # balises seulement : le gabarit montré en bloc de code les garde.
        parts = re.split(r"(?ms)(^```[a-z]*\n.*?\n```$|<pre\b.*?</pre>)", body)
        body = "".join(
            p
            if p.startswith(("<pre", "```"))
            else re.sub(
                r"<(?:form|textarea|select)\b[^>]*>",
                lambda m: re.sub(
                    r' data-(?:(?:markdown|multiselect|reference)-labels|form-[a-z-]+)="[^"]*"', "", m.group()
                ),
                p,
            )
            for p in parts
        )
    body = body.replace("{{github}}", build.GITHUB)
    if meta["section"] != "docs":
        return body
    path = meta["path"]
    plain = FENCE.sub("", body)
    return (
        f'<div class="doc">{docs_nav(lang, path)}<article class="prose"><h1>{meta["h1"]}</h1>'
        f"{body}{next_doc(lang, path)}</article>{build.toc(lang, plain)}</div>"
    )


def literal(lang: str, body: str, codes: dict[str, list[tuple[str, str]]]) -> str:
    """Le gabarit d'une seule langue : le HTML tel quel, `{` échappé dans le
    texte (`{{` ouvrirait une balise de gabarit), les blocs de code."""
    page = Page("", codes)
    out = []
    for tk in tokens(body):
        if tk.kind == "fence":
            out.append(page.code(lang, tk.fence))
        elif tk.kind == "text":
            out.append(tk.raw.replace("{", "&#123;").replace("}", "&#125;"))
        else:
            # Une balise n'a pas de `{{` voulu : une accolade dans une valeur
            # d'attribut (le `data-rules` JSON d'une démo rendue par Lingot)
            # est écrite en référence, que le navigateur relit à l'identique.
            out.append(tk.raw.replace("{", "&#123;").replace("}", "&#125;"))
    return "".join(out)


LINK = re.compile(r'\s(?:href|src|action|formaction)="(/[^/"][^"]*|/)"')


def links(body: str) -> set[str]:
    """Les adresses locales des liens, sans requête ni ancre : ce que Lingot
    compare entre les versions d'un gabarit (E0506)."""
    return {re.split(r"[?#]", m.group(1))[0] for m in LINK.finditer(body)}


def head_lang(m: dict, extra: str = "") -> str:
    """Le `{{#head}}` d'une version : titre, description et Open Graph dans
    sa langue, l'adresse par `{{request.url}}`."""
    title, desc = html.escape(m["title"]), html.escape(m["description"])
    return (
        "{{#head}}"
        f"<title>{title}</title>"
        f'<meta name="description" content="{desc}">'
        f'<meta property="og:title" content="{title}">'
        f'<meta property="og:description" content="{desc}">'
        '<meta property="og:url" content="{{request.url}}">'
        f"{extra}"
        "{{/head}}\n"
    )


def head_block(scope: str, meta: dict[str, dict], site_origin: str, extra: str = "") -> str:
    title = CAT.named(f"{scope}.meta.title", meta["en"]["title"], meta["fr"]["title"])
    desc = CAT.named(f"{scope}.meta.description", meta["en"]["description"], meta["fr"]["description"])

    # Open Graph : `{{t}}` n'est pas admis dans `<meta property>` (E0501),
    # d'où le texte écrit dans chaque langue, et l'adresse en entier.
    def og(lang: str) -> str:
        m = meta[lang]
        prefix = "" if lang == LANGS[0] else f"/{lang}"
        return (
            f'<meta property="og:title" content="{html.escape(m["title"])}">'
            f'<meta property="og:description" content="{html.escape(m["description"])}">'
            f'<meta property="og:url" content="{site_origin}{prefix}{m["path"]}">'
        )

    return (
        "{{#head}}"
        f"<title>{t(title)}</title>"
        f'<meta name="description" content="{t(desc)}">'
        f"{branch(og('fr'), og('en'))}"
        f"{extra}"
        "{{/head}}\n"
    )


# ---------------------------------------------------------------- mise en page


def rail_label(key: str) -> str:
    en = next(x for x in build.LANGS["en"]["rail"] if x[0] == key)[2]
    fr = next(x for x in build.LANGS["fr"]["rail"] if x[0] == key)[2]
    return CAT.named(f"site.rail.{key}", en, fr)


def layout(sections: dict[str, list[str]]) -> str:
    def pair(name: str, k: str) -> str:
        return CAT.named(f"site.{name}", build.LANGS["en"][k], build.LANGS["fr"][k])

    rail = []
    for key, href, _, ico in build.LANGS["en"]["rail"]:
        # `request.section` : le premier segment de l'adresse, sans la
        # langue (rapport n° 52, B7). L'accueil n'en a pas, comme une page
        # d'erreur : son chemin le désigne.
        segs = sorted({p.strip("/").split("/")[0] for p in sections.get(key, [])})
        if segs == [""]:
            cond = "request.path == '/' or request.path == '/fr/'"
        else:
            cond = " or ".join(f"request.section == '{x}'" for x in segs)
        link = f"{build.icon(ico)}<span>{t(rail_label(key))}</span></a>"
        rail.append(
            "{{#if " + cond + "}}" + f'<a href="{href}" aria-current="page">' + "{{else}}" + f'<a href="{href}">' + "{{/if}}" + link
        )
    # Le lien de langue : la même page dans l'autre langue (Lingot écrit
    # l'adresse) ; sur une page d'erreur, la racine de l'autre langue.
    lang_name = CAT.named("site.lang.name", "Français", "English")
    lang_short = CAT.named("site.lang.short", "FR", "EN")
    rail.append(
        "{{#if request.lang == 'fr'}}"
        f'<a class="rail-out rail-lang" href="/_lingot/lang/en" hreflang="en" lang="en" aria-label="{t(lang_name)}">'
        "{{else}}"
        f'<a class="rail-out rail-lang" href="/_lingot/lang/fr" hreflang="fr" lang="fr" aria-label="{t(lang_name)}">'
        "{{/if}}"
        f'<b aria-hidden="true">{t(lang_short)}</b><span>{t(lang_name)}</span></a>'
    )
    rail.append(f'<a href="{build.GITHUB}">{build.icon("github")}<span>{t(CAT.named("site.github", "GitHub", "GitHub"))}</span></a>')
    foot_keys = ["docs", "components", "demos", "references", "poc", "progress", "source", "license"]
    foot = [CAT.named(f"site.foot.{k}", e, f) for k, e, f in zip(foot_keys, build.LANGS["en"]["foot"], build.LANGS["fr"]["foot"])]
    a, k, m, r, b, e, c, d = (t(x) for x in foot)
    preload = "".join(
        f'<link rel="preload" href="/fonts/{f}" as="font" type="font/woff2" crossorigin>\n'
        for f in ("alfa-slab-one-400-normal.woff2", "fira-sans-400-normal.woff2")
    )
    # Titre et description par défaut : ceux de la page 404 du site, la
    # seule qui les garde (une page d'erreur prend la mise en page). Le bloc
    # vient après `site.css` : la feuille du catalogue, que la page
    # `components` y ajoute, doit la suivre (ordre des couches).
    nf_title = CAT.named("site.default.title", "Page not found, Lingot", "Page introuvable, Lingot")
    nf_desc = CAT.named("site.default.description", "This page does not exist.", "Cette page n'existe pas.")
    return f"""<!doctype html>
<html lang="{{{{request.lang}}}}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta property="og:type" content="website">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
{preload}<link rel="stylesheet" href="/static/site.css">
{{{{#head}}}}<title>{t(nf_title)}</title><meta name="description" content="{t(nf_desc)}">{{{{/head}}}}
</head>
<body>
<a class="skip" href="#content">{t(pair("skip", "skip"))}</a>
<header class="rail"><a class="rail-logo" href="/" aria-label="{t(pair("logo", "logo"))}">{build.LOGO}</a><nav aria-label="{t(pair("main_nav", "main_nav"))}">{"".join(rail)}</nav></header>
<main id="content">
{{{{> content}}}}
</main>
<footer class="foot"><div class="wrap">
<p class="foot-name">{t(CAT.named("site.name", "Lingot", "Lingot"))}</p>
<ul>
<li><a href="/docs/">{a}</a></li>
<li><a href="/components/">{k}</a></li>
<li><a href="/demos/">{m}</a></li>
<li><a href="/references/">{r}</a></li>
<li><a href="/poc/">{b}</a></li>
<li><a href="/progress/">{e}</a></li>
<li><a href="{build.GITHUB}">{c}</a></li>
<li><a href="{build.GITHUB}/blob/main/LICENSE">{d}</a></li>
</ul>
<p>{t(pair("foot_note", "foot_note"))}</p>
</div></footer>
</body>
</html>
"""


# ---------------------------------------------------------------- écriture

NOT_FOUND_FR = {
    "title": "Page introuvable, Lingot",
    "description": "Cette page n'existe pas.",
    "body": """<section class="band band-ink page-head">
<div class="wrap">
<h1>Cette page n'existe pas.</h1>
<p class="lede">L'adresse est peut-être mal écrite, ou la page a changé de place. <span lang="en">This page does not exist.</span></p>
<p class="actions"><a class="button" href="/">Retour à l'accueil</a><a class="button button-ghost" href="/_lingot/lang/en" lang="en">Home in English</a></p>
</div>
</section>
""",
}


def origin() -> str:
    conf = tomllib.loads((APP / "lingot.toml").read_text(encoding="utf-8"))
    return conf["seo"]["origin"].rstrip("/")


PARTS = ("templates", "messages", "static", "public")


def main() -> None:
    """Écrit l'application dans un dossier à part, puis remplace l'ancienne
    d'un coup : un import qui échoue en route laisse `app/` intact
    (10 décembre 2026 : un échec au milieu avait vidé `templates/`, et le
    site publié avec)."""
    global APP
    final = APP
    with tempfile.TemporaryDirectory(dir=final.parent) as tmp:
        APP = Path(tmp)
        shutil.copy(final / "lingot.toml", APP / "lingot.toml")
        try:
            build_app()
        finally:
            APP = final
        for d in PARTS:
            if (final / d).exists():
                shutil.rmtree(final / d)
            shutil.move(str(Path(tmp) / d), str(final / d))
        shutil.move(str(Path(tmp) / "pages.lingot"), str(final / "pages.lingot"))


def build_app() -> None:
    site_origin = origin()
    for d in PARTS:
        (APP / d).mkdir(parents=True)

    metas: dict[tuple[str, str], dict] = {}
    pages = []
    per_lang: list[str] = []
    sections: dict[str, list[str]] = {}
    for src in sorted((SITE / "pages" / "en").glob("*.html")):
        meta_en, body_en = read("en", src)
        fr_src = SITE / "pages" / "fr" / src.name
        metas[("en", meta_en["path"])] = meta_en
        if meta_en["path"] == "/404.html":
            # `templates/404.html` (rapport n° 52, B1), une version par
            # langue : le site n'a qu'une page, en anglais avec une phrase
            # en français ; la version française en est la traduction.
            # L'autre langue par son lien de langue (Lingot y mène à sa racine).
            body_en = body_en.replace('href="/fr/"', 'href="/_lingot/lang/fr"')
            for lang, m, b in (("en", meta_en, body_en), ("fr", NOT_FOUND_FR, NOT_FOUND_FR["body"])):
                (APP / "templates" / f"404.{lang}.html").write_text(
                    "{{#head}}"
                    f"<title>{html.escape(m['title'])}</title>"
                    f'<meta name="description" content="{html.escape(m["description"])}">'
                    "{{/head}}\n" + literal(lang, b, {"en": [], "fr": []}).strip("\n") + "\n",
                    encoding="utf-8",
                )
            continue
        meta_fr, body_fr = read("fr", fr_src)
        metas[("fr", meta_fr["path"])] = meta_fr
        assert meta_en["path"] == meta_fr["path"] and meta_en["section"] == meta_fr["section"], src.name
        sections.setdefault(meta_en["section"], []).append(meta_en["path"])
        scope = src.stem.replace("-", "_")
        en, codes_en = fences(main_html("en", meta_en, body_en))
        fr, codes_fr = fences(main_html("fr", meta_fr, body_fr))
        extra = ""
        if meta_en["section"] == "components":
            css = build.json.loads(build.COMPONENTS.read_text(encoding="utf-8"))["css"].lstrip("/")
            extra = f'<link rel="stylesheet" href="/static/{css}">'
        codes = {"en": codes_en, "fr": codes_fr}
        name = f"{src.stem}.html"
        if links(en) == links(fr):
            for lang, m, b in (("en", meta_en, en), ("fr", meta_fr, fr)):
                (APP / "templates" / f"{src.stem}.{lang}.html").write_text(
                    head_lang(m, extra) + literal(lang, b, codes).strip("\n") + "\n", encoding="utf-8"
                )
            per_lang.append(name)
        else:
            body = convert(scope, en, fr, codes)
            (APP / "templates" / name).write_text(
                head_block(scope, {"en": meta_en, "fr": meta_fr}, site_origin, extra) + body.strip("\n") + "\n", encoding="utf-8"
            )
        pages.append((meta_en["path"], name))

    (APP / "templates" / "base.html").write_text(layout(sections), encoding="utf-8")
    CAT.write(APP / "messages")

    decl = [
        "-- Produit par examples/lingot-run/tools/import.py depuis site/pages : ne pas modifier.",
        "-- Chaque page existe en anglais à sa place et en français sous /fr/ ([i18n] path = true).",
        "-- Toutes sont publiques et gardées par un cache partagé une heure.",
        "",
    ]
    for path, name in sorted(pages):
        decl.append(f"page \"{path}\" () cache interval '{CACHE}' render \"{name}\" layout \"base.html\";")
    (APP / "pages.lingot").write_text("\n".join(decl) + "\n", encoding="utf-8")

    # Feuilles et polices : `static/` (servi sous /static/), adresses des
    # polices réécrites ; le reste à la racine par `public/`.
    css = (SITE / "static" / "site.css").read_text(encoding="utf-8")
    # La page d'erreur est celle de Lingot (un `<h1>` dans `<main>`) : le
    # bandeau sombre des en-têtes de page du site, à défaut de son contenu.
    css += (
        "\n/* Page d'erreur de Lingot, dans le bandeau des en-têtes (tools/import.py). */\n"
        "main > h1[data-lingot-status] { margin: 0; padding: 4rem max(2rem, calc((100% - 68rem) / 2)) 3.5rem;"
        " background: var(--ink); color: #fff; font-size: clamp(2.2rem, 4.4vw, 3.5rem); }\n"
    )
    (APP / "static" / "site.css").write_text(css, encoding="utf-8")
    # Les polices gardent leur adresse, `/fonts/` : `public/fonts/`
    # (rapport n° 52, B4).
    (APP / "public" / "fonts").mkdir()
    for f in FONTS:
        shutil.copy(SITE / "static" / "fonts" / f, APP / "public" / "fonts" / f)
    # Les images aussi : `/img/`, dans `public/img/`.
    shutil.copytree(SITE / "static" / "img", APP / "public" / "img")
    for f in (SITE / "static").glob("components.*.css"):
        shutil.copy(f, APP / "static" / f.name)
    shutil.copy(SITE / "static" / "favicon.svg", APP / "public" / "favicon.svg")
    build.ORIGIN = site_origin
    (APP / "public" / "llms.txt").write_text(build.llms(metas), encoding="utf-8")
    (APP / "public" / "robots.txt").write_text(
        f"User-agent: *\nAllow: /\nSitemap: {site_origin}/sitemap.xml\n", encoding="utf-8"
    )
    print(f"{len(pages)} pages ({len(per_lang)} with one template per language), {len(CAT.msgs)} messages -> {APP}")


if __name__ == "__main__":
    main()
