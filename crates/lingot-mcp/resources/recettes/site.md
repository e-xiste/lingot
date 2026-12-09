# Recette : site public

Une adresse stable par langue, des pages qu'un CDN garde, des fichiers à la racine.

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
<html lang="{{request.lang}}">
<a href="/docs">{{t 'nav.docs'}}</a>            <!-- /en/docs sur une page anglaise -->
<a href="/_lingot/lang/en">{{t 'lang.en'}}</a>  <!-- cette page en anglais -->
```

- `/docs` sert le français, `/en/docs` l'anglais ; `/en` va à `/en/`, `/fr/docs` à `/docs` (308). Ni cookie ni `Accept-Language` : `request.lang` vient du chemin.
- Les liens `href` (et `lingot-then`, `action` d'un `<form method="get">`) vers une page gardent la langue. Pas de préfixe pour `/static/`, `/api/`, `/_lingot/`, `/_action/` ni un `download`.
- Chaque page reçoit, avant `</head>`, `<link rel="canonical">` et un `<link rel="alternate" hreflang>` par langue, `x-default` compris, sur `origin`.
- Page sous un code de langue (`/en/x`) : E0508 ; lien de langue avec `?then=` : E0515.
- `cache` (1 s à 1 jour) : `Cache-Control: public, max-age`, `ETag`, 304, aucun cookie. Refusé (E0523) avec `authenticated`, une vue non `public` ou qui lit `session.user_id`, `session.*`, `request.error`, `request.input`, `request.result`, un formulaire `lingot-action`, `lingot-live`, ou une langue tirée d'un cookie (deux langues sans `path`).
- `public/` est servi à la racine : `robots.txt`, `llms.txt`, `favicon.ico`, `.well-known/...`. Extensions de `static/` et `xml`, 1 Mio, 50 fichiers ; jamais l'adresse d'une page (E0108).
- Le sitemap liste les pages `cache` sans paramètre de chemin, dans chaque langue, avec `hreflang`.
