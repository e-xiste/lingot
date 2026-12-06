# Recette : une page qui se met à jour en direct (`lingot-live`)

Marque la zone à tenir à jour ; rien d'autre à écrire :

```html
<h1>Réservations du jour</h1>
<ul lingot-live>
  {{#each bookings.rows as b}}
    <li>{{b.start}} {{b.client}} ({{b.status}})</li>
  {{else}}
    <li>Aucune réservation.</li>
  {{/each}}
</ul>
```

Dès qu'une action écrit (formulaire, API, travail planifié, d'un autre visiteur ou du même), la zone affiche les nouvelles lignes, sans recharger la page.

- Comment : Lingot ajoute à la page son propre script, le seul qu'il sert. Le serveur signale « quelque chose a changé », le navigateur relit la page courante et remplace le contenu de chaque zone. Tu n'écris pas de JavaScript ; `<script>` reste refusé.
- Sécurité : la relecture est une requête ordinaire de la page, sous ses règles d'accès. Le signal ne porte aucune donnée ; il est public et dit seulement qu'une écriture a eu lieu.
- `lingot-live` est un attribut nu, sur l'élément qui entoure ce qui change (liste, tableau, compteur). Plusieurs zones par page ; jamais dans un `{{#if}}`, un `{{#each}}` ou une autre zone (E0512) : entoure le bloc.
- Hors de la zone : les formulaires (une saisie en cours retarde la mise à jour, puis est remplacée) et les messages d'une action (`request.error`, `request.result` sont vides à la relecture).
- Ce qui déclenche : une action qui écrit au moins une ligne, une inscription. Pas une action refusée ou sans effet, ni une connexion.
- Si la page n'est plus accessible (session fermée, accès retiré), elle se recharge : connexion ou page d'erreur.
- Délai : une seconde au plus entre deux relectures. Un onglet caché attend d'être affiché.
- Coût : chaque visiteur d'une page en direct la relit après une écriture, quelle que soit la table. Réserve `lingot-live` aux pages qui en ont besoin, vues bornées.
- Limites : 10 000 visiteurs en direct, 64 par adresse ; au-delà la page reste lisible, sans mise à jour, et réessaie.
