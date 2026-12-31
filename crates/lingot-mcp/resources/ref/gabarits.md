# Référence : gabarits et formulaires

Complète `lingot://spec` (syntaxe, chemins, conditions, un formulaire d'exemple). Composants `ui="..."` et classes : `lingot://ui`.

## Gabarits

- `{{> nom p=ligne}}`, `{{date x}}`, `{{money x 'EUR'}}`, `{{number x}}`, `{{links x}}`, onglet courant : recette `gabarits`.
- Texte saisi sur plusieurs lignes : `<p class="whitespace-pre-line">{{x}}</p>` garde ses sauts de ligne (`whitespace-pre-wrap` : ses espaces aussi) ; `{{links x tag='/t/'}}` seulement pour lier `#mot` ou `@nom`.
- Autres chemins : `request.target`, `request.lang`, `request.theme`, `request.section`, `request.url`.
- Un `array` : `{{#each n.keywords as k}}`.
- `{{else if c}}` : dans un `{{#if}}`, autant qu'il faut, avant le `{{else}}` final ; pas dans un `{{#each}}`.
- Attribut booléen conditionnel, dans la balise : `<option value="a" {{#if x.color == 'a'}}selected{{/if}}>`. Admis : `checked` (`input`), `selected` (`option`), `disabled`, `required`, `readonly`, seul dans son `{{#if}}`, sans `{{else}}`. Une valeur d'attribut s'interpole : `aria-pressed="{{p.liked}}"` rend `true` ou `false`. Le reste (`ui`, `class`, `lingot-action`) : deux éléments dans `{{#if}}`/`{{else}}`.
- Direct : `<ul lingot-live>` se relit quand une action écrit (recette `direct`).
- Langues : `{{t 'clé'}}`, recette `traductions`.
- Interdits : `<script>`, `on*` (recettes `modules-client`, `carte`) ; toute interpolation dans `<style>`, `style=`, un commentaire, `<meta>` (sauf `content` d'une description), `<base>`, une animation SVG ou un attribut `url()`.
- Attributs d'URL (commencent par `/`, `?` ou `#`) : `href`, `src`...
- Styles : `[ui]`, composants, icônes, Tailwind 4 (recette `interface`) ; sinon `static/*.css`, liée par `<link rel="stylesheet" href="/static/app.css">` : une classe que la feuille déclare (`.chart { ... }`) s'écrit dans `class` ; non déclarée, E0519 propose la voisine. `style=`, `<style>` neutralisés.

## Formulaires

- `\r\n` lu `\n`.
- `lingot-then` est calculé à l'affichage ; ouvrir la ligne créée : `redirect`, `ref/actions`.
- Échec : 303 vers la page (en-tête `X-Lingot-Error`), `request.error` (code ; `rate_limited` : `request.retry_after`, secondes, recette `debit`), `request.error_field` (champ), `request.input.<champ>` (saisie) : recette `formulaires`. Un `check ... status 403` aussi : par un formulaire, 303 et le code ; le statut ne vaut que par l'API (`lingot try` montre les deux).
- Refusé par la règle de l'action : page 403, sans `request.error`. Ne propose le formulaire qu'à qui a le droit : entoure-le d'un `{{#if}}` sur une colonne de la vue, comparaison ou prédicat projeté (`can_edit(n.notebook_id) as editable`).
- Champ envoyé vide : défaut du paramètre. Champ inconnu : ignoré (l'API le refuse). Champ répété : la dernière valeur compte, donc tout champ, caché compris, est forgeable ; la `policy` juge la valeur reçue.
- `<form method="get" action="/chemin">` est libre (filtres) ; un `post` exige `lingot-action`.
- Sans rechargement : recette `formulaire-direct` ; bouton d'action (j'aime, suivre) dans une zone `lingot-live` : recette `direct` ; tableur : recette `tableau-editable` ; texte mis en forme : recette `markdown` ; `<select multiple>` (`json`), référence (`id` relu, E0524) : recette `selecteurs`.
