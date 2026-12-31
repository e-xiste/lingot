# Recette : export CSV ou JSON, document imprimable

```sql
view my_entries(q text = null) as
  select e.id, e.created_at, e.label, e.amount
  from entries e
  where e.owner = session.user_id and (:q is null or contains(lower(e.label), lower(:q)))
  order by e.created_at desc, e.id desc
  page 500;
policy my_entries: authenticated;
download "/exports/entries.csv" (q text = null) from my_entries(q => :q) as csv;
```

```html
<a href="/exports/entries.csv?q={{params.q}}" download>CSV</a>
```

- Vue de liste : `page n` (toutes les pages sont lues) ou `limit n`, une valeur par colonne (pas d'`array`). Dernier segment du chemin = nom du fichier, littéral : minuscules, chiffres, `.`, `_`, `-`, fin `.csv`. Ni `cursor` ni `limit` (E0605).
- Accès : règle de la vue, réponses d'une page (connexion, 403, 400, code d'un `check`).
- Fichier : UTF-8 avec BOM, fins de ligne CRLF, en-têtes = noms des colonnes. Un texte qui commence par `=`, `+`, `-`, `@`, une tabulation ou une fin de ligne prend `'` en tête : jamais une formule. Horodatage à l'heure de `[server] timezone` (`2026-12-08 14:05:09`).
- Avec `[i18n]` : en-tête = message `csv.<vue>.<colonne>`, obligatoire. Séparateur `,` et point décimal dans toutes les langues ; `as csv local` : `;` et virgule décimale en `fr`, `de`, `es`, `it`, `pt`, `nl` (Excel).
- Lu par paquets de 1 000 lignes : mémoire bornée. Au-delà de `[server] max_export_rows` (1 000 000), ou si la règle refuse en cours de route, la réponse est coupée : le téléchargement échoue, jamais tronqué en silence. 2 exports à la fois par compte, 8 en tout (503 `busy`) : `[server] max_exports_per_client`, `max_exports`, 1 à 64.
- `as csv plain` : sans BOM. `as json` (fichier `.json`) : `{"rows": [...]}`, lignes écrites comme l'API, `array` admis. `max 10000` après l'un ou l'autre : les 10 000 premières lignes, fichier complet. `(sort text = null) ... from v(sort => :sort)` : un tri de `sort (...)`, sinon 400.

Document imprimable (facture, fiche, rapport) : une page ordinaire et une feuille d'impression dans `static/`. Le navigateur imprime ou enregistre en PDF (Ctrl+P) ; pas de bouton, faute de JavaScript.

```css
@page { size: A4; margin: 15mm; }
@media print {
  header, nav, form { display: none; }
  tr, .line { break-inside: avoid; }
  .invoice + .invoice { break-before: page; }
}
```
