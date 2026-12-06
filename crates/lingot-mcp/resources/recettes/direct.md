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
- Sécurité : la relecture est une requête ordinaire de la page, sous ses règles d'accès et avec les `load` de ce visiteur. Le signal ne porte aucune donnée.
- `lingot-live` est un attribut nu, sur l'élément qui entoure ce qui change : une liste, un tableau, un compteur. Plusieurs zones par page ; ne les imbrique pas ; leur nombre ne dépend pas des données (pas de zone dans un `{{#each}}`).
- Une zone où le visiteur est en train de saisir (champ, liste déroulante) attend qu'il en sorte : laisse plutôt le formulaire hors de la zone.
- Délai : une seconde au plus entre deux relectures ; les écritures rapprochées n'en font qu'une.
- Coût : chaque visiteur d'une page en direct la relit après une écriture, quelle que soit la table écrite. Réserve `lingot-live` aux pages qui en ont besoin et garde leurs vues bornées.
- Sans JavaScript dans le navigateur, la page reste lisible, sans mise à jour.
- Le gabarit commun peut porter une zone (un compteur dans l'en-tête).
