# Site lingot.run

Site statique du projet : accueil, POC et tests, début de documentation. HTML et CSS, aucun JavaScript, aucune dépendance.

- `pages/` : une page par fichier (en-tête `clé: valeur`, `---`, puis HTML ; code entre ```).
- `static/` : feuille de style, polices (Alfa Slab One, Fira Sans, Fira Mono, licence OFL), en-têtes HTTP.
- `build.py` : assemble le tout dans `dist/` (Python 3, bibliothèque standard).

```sh
python3 site/build.py                         # assembler
python3 -m http.server -d site/dist 8787      # relire en local
cd site && npx wrangler deploy                # publier (CLOUDFLARE_ACCOUNT_ID si plusieurs comptes)
```

Les chiffres du site viennent de `docs/journal-de-bord.md` et de `mesures/` : quand ils changent, les pages `pages/index.html` et `pages/poc.html` se mettent à jour à la main.
