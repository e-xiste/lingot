# Référence : gabarits et formulaires

Complète `lingot://spec` (syntaxe, chemins, conditions, un formulaire d'exemple). Composants `ui="..."` et classes : `lingot://ui`.

## Gabarits

- `{{> nom p=ligne}}`, `{{date x}}`, `{{links x}}`, onglet courant : recette `gabarits`.
- Autres chemins : `request.target`, `request.lang`, `request.theme`, `request.section`, `request.url`.
- Un `array` : `{{#each n.keywords as k}}`.
- Direct : `<ul lingot-live>` se relit quand une action écrit (recette `direct`).
- Langues : `{{t 'clé'}}`, recette `traductions`.
- Interdits : `<script>`, `on*` (recettes `modules-client`, `carte`) ; toute interpolation dans `<style>`, `style=`, un commentaire, `<meta>` (sauf `content` d'une description), `<base>`, une animation SVG ou un attribut `url()`.
- Attributs d'URL (commencent par `/`, `?` ou `#`) : `href`, `src`...
- Styles : `[ui]`, composants, icônes, Tailwind 4 (recette `interface`) ; sinon `static/*.css` ; `style=`, `<style>` neutralisés.

## Formulaires

- `\r\n` lu `\n`.
- `lingot-then` est calculé à l'affichage ; ouvrir la ligne créée : `redirect`, `ref/actions`.
- Échec : 303 vers la page (en-tête `X-Lingot-Error`), `request.error` (code), `request.error_field` (champ), `request.input.<champ>` (saisie) : recette `formulaires`.
- Refusé par la règle de l'action : page 403, sans `request.error`. Ne propose le formulaire qu'à qui a le droit : entoure-le d'un `{{#if}}` sur une colonne de la vue, comparaison ou prédicat projeté (`can_edit(n.notebook_id) as editable`).
- Champ envoyé vide : défaut du paramètre.
- `<form method="get" action="/chemin">` est libre (filtres) ; un `post` exige `lingot-action`.
- Sans rechargement : recette `formulaire-direct` ; tableur : recette `tableau-editable` ; texte mis en forme : recette `markdown` ; `<select multiple>` (`json`), référence (`id` relu, E0524) : recette `selecteurs`.
