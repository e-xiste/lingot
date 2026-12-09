# Recette : traductions

Un catalogue par langue, une clé par texte ; tout est vérifié à la compilation.

```toml
[i18n]
languages = "fr en" # la première est la langue par défaut
```

```toml
# messages/fr.toml ; messages/en.toml a les mêmes clés
nav.home = "Accueil"
lang.en = "English"
note.by = "Note de {name}, le {at}"
note.likes.one = "{count} j'aime"
note.likes.other = "{count} j'aime"
```

```html
<html lang="{{request.lang}}">
<a href="/">{{t 'nav.home'}}</a>
<p title="{{t 'note.by' name=n.author at=n.created_at}}">{{t 'note.likes' count=n.likes}}</p>
<a href="/_lingot/lang/en?then={{request.target}}">{{t 'lang.en'}}</a>
```

- Langue d'une requête : celle choisie par le lien `/_lingot/lang/<code>` (cookie), sinon `Accept-Language`, sinon la première. `{{request.lang}}` la donne ; `{{request.target}}` (chemin et requête) ramène à la même page, `{{request.path}}` sans la requête.
- Une ligne par clé, `"..."` (échappements `\"`, `\\`), paramètres `{nom}`. Du texte seul : aucune balise, tout est échappé.
- Pluriel : `.one` et `.other` (`ja`, `zh`, `ko` : `.other` seul), appelé par sa clé avec `count=` (un `int`).
- Valeurs écrites selon la langue : `int`, `decimal`, `date`, `timestamp` (fuseau de l'application). Booléen, énumération : choisir le message par `{{#if}}`.
- Refusés : clé absente d'une langue, paramètres différents, clé inutilisée (E0228), appel faux (E0227), texte en dur quand il y a deux langues (E0516 : contenu, `title`, `alt`, `<meta>` description, `aria-*`, `value` d'un bouton ou d'un champ texte sans `name`, chaînes CSS montrées), `<html>` sans `lang="{{request.lang}}"` (E0515).
- Texte long (documentation, article) : un gabarit par langue, `templates/page.fr.html` et `page.en.html`, texte en dur, mêmes liens et valeurs ; `render "page.html"` choisit la version de `request.lang` (E0506).
- Langues : `en`, `fr`, `de`, `es`, `it`, `pt`, `nl`, `ja`, `zh`, `ko`.
