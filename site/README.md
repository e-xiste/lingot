# Site lingot.run

Les pages du site : accueil, POC et tests, documentation. HTML et CSS, aucun JavaScript.

Depuis le 10 décembre 2026, **lingot.run est servi par Lingot** : `examples/lingot-run/tools/import.py` convertit ces pages en application Lingot (`examples/lingot-run/app`), que l'image des démos sert derrière Caddy (service `site`, port 8806), avec Cloudflare devant en cache (`s-maxage`). La version statique (`build.py`, `dist/`) reste la source des pages, sert aux contrôles (liens, `compare.py`) et est gardée en secours sur workers.dev.

- `pages/en/` et `pages/fr/` : une page par fichier et par langue, anglais à la racine du site, français sous `/fr/`. Toute page existe dans les deux langues, sous le même `path`. Format : une page par fichier (en-tête `clé: valeur`, `---`, puis HTML ; code entre ```).
- `static/` : feuille de style, polices (Alfa Slab One, Fira Sans, Fira Mono, licence OFL), en-têtes HTTP.
- `build.py` : assemble le tout dans `dist/` (Python 3, bibliothèque standard).

```sh
python3 site/build.py                         # assembler
python3 -m http.server -d site/dist 8787      # relire en local
python3 examples/lingot-run/tools/import.py   # régénérer l'application Lingot
lingot check examples/lingot-run/app           # vérifier
# publier : reconstruire l'image des démos (demo/Dockerfile) et relancer le service « site »
cd site && npx wrangler deploy                # secours statique sur workers.dev seulement
```

Une page « Lingot face à Symfony » par démo (`/demos/<démo>/`) est écrite par `python3 site/compare.py` depuis `mesures/` et `site/compare/` (`<démo>.json`, `<démo>.fr.html`, `<démo>.en.html`) : on modifie ces sources, pas la page produite dans `pages/`. Mode d'emploi dans `mesures/comparer/README.md`.

Les chiffres du site viennent de `docs/journal-de-bord.md` et de `mesures/` : quand ils changent, les pages `index.html` et `poc.html` des deux langues se mettent à jour à la main.
