# Recette : site public

Une adresse par langue, des pages qu'un CDN garde, des fichiers à la racine.

```toml
[i18n]
languages = "fr en"   # fr à la racine, en sous /en/
path = true
[seo]
origin = "https://example.com"
sitemap = true
```

```sql
page "/docs/" () cache interval '1 hour' render "docs.html" layout "base.html";
```

```html
<!-- base.html -->
<head>{{#head}}<title>{{t 'site.name'}}</title>{{/head}}</head>
<body class="s-{{request.section}}"><a href="/docs/">{{t 'nav.docs'}}</a>  <!-- /en/docs/ en anglais -->
<a href="/_lingot/lang/en">{{t 'lang.en'}}</a>  <!-- cette page en anglais -->
<!-- docs.fr.html et docs.en.html : texte en dur, mêmes liens -->
{{#head}}<title>Docs</title><meta property="og:url" content="{{request.url}}">{{/head}}
```

- `/docs/` en français, `/en/docs/` en anglais ; `/docs` mène à `/docs/` (308). `request.lang` vient du chemin.
- Les liens vers une page gardent la langue. Avant `</head>`, Lingot écrit `canonical` et `hreflang` (à la main : E0501). Avec une seule langue, `[seo] origin` suffit pour le `canonical` (une liste `numbered` y garde `?page=N`).
- `{{#head}}` d'une page remplace celui de `base.html` : `<title>`, `<meta>`, `<link>`, sans texte. `{{t}}` admis dans `content` de `description`, `og:title`, `og:description`, `twitter:*`. `og:image` et `twitter:image` : un fichier du site, `content="/img/og.webp"` ou `content="{{article.cover}}"` (un `text` qui tient `/…`), rendu absolu sur `[seo] origin`. Données structurées : `{{#jsonld}}{"@context": "https://schema.org", "@type": "Article", "headline": "{{a.title}}"}{{/jsonld}}` dans le `{{#head}}`, valeurs dans des chaînes seulement, sans condition ni boucle (E0120).
- Texte long : `docs.<code>.html` par langue (E0506 si une manque ou si les liens diffèrent) ; texte court : `{{t}}`.
- `request.section` : `docs` sur `/en/docs/x/`. `request.url` : adresse absolue (`og:url`).
- `templates/404.html` : route inconnue, `returns one` vide ; mise en page de `login_page`, sinon de la 1re page qui en a une ; sans formulaire.
- `cache` : `s-maxage`, le navigateur revalide (304) ; corps gardé jusqu'à la prochaine écriture. E0523 avec `authenticated`, une vue non `public` ou qui lit `session.user_id`, un formulaire, `lingot-live`.
- Pages à paramètre au sitemap : `page "/jeux/{jeu}/{slug}/" (...) ... sitemap guides_listes render ...` ; vue `public` sans paramètre, une colonne par paramètre du chemin (`s.slug as jeu, g.slug`), `lastmod` facultative, lue à chaque demande : seul ce qu'elle rend est listé (E0525).
- `public/` servi à la racine, 3 niveaux : `robots.txt`, `fonts/a.woff2`, `favicon.ico` (sinon 204) ; pas l'adresse d'une page (E0108).
- `{{#code lingot}}...{{/code}}` (`html`, `sh`, `toml`, `json`, `text`) : code coloré, échappé (E0120).
