# Recette : site public

Une adresse par langue, des pages qu'un CDN garde, des fichiers à la racine.

```toml
[i18n]
languages = "fr en"   # fr à la racine, en sous /en/
path = true
[seo]
origin = "https://example.com"
sitemap = true        # /sitemap.xml
```

```sql
page "/docs" () load items = recent() cache interval '1 hour' render "docs.html" layout "base.html";
```

```html
<!-- base.html -->
<head>{{#head}}<title>{{t 'site.name'}}</title>{{/head}}</head>
<a href="/docs">{{t 'nav.docs'}}</a>  <!-- /en/docs en anglais -->
<a href="/_lingot/lang/en">{{t 'lang.en'}}</a>  <!-- cette page, en anglais -->
<!-- docs.html : remplace le {{#head}} de base.html -->
{{#head}}<title>{{t 'docs.title'}}</title><meta name="description" content="{{t 'docs.summary'}}">{{/head}}
```

- `/docs` sert le français, `/en/docs` l'anglais ; `/en` va à `/en/`, `/fr/docs` à `/docs` (308). `request.lang` vient du chemin.
- Les liens vers une page (`href`, `lingot-then`...) gardent la langue ; pas `/static/`, `/api/`, un `download`.
- Avant `</head>` : `canonical`, un `alternate hreflang` par langue et `x-default`, sur `origin`.
- `{{#head}}` : `<title>`, `<meta>`, `<link>`, une fois, hors bloc.
- Page sous un code de langue : E0508 ; lien de langue avec `?` ou `#` : E0515.
- `cache` (1 s à 1 jour) : `public, max-age`, `ETag`, 304, aucun cookie, rendue pour un anonyme. Refusé (E0523) avec `authenticated`, une vue non `public` ou qui lit `session.user_id`, `session.*`, `request.error`, un formulaire `lingot-action`, `lingot-live`.
- `public/`, vrai dossier, servi à la racine : `robots.txt`, `favicon.ico` (sinon 204), `.well-known/...` ; extensions de `static/` et `xml` ; jamais l'adresse d'une page (E0108).
- Le sitemap liste les pages `cache` sans paramètre de chemin, dans chaque langue.
- `page "/docs/"` : barre finale, `/docs` mène à `/docs/` (308).
- `{{#code lingot}}...{{/code}}` (ou `html`, `sh`, `toml`, `json`, `text`) : code coloré, échappé, non traduit (E0120).
