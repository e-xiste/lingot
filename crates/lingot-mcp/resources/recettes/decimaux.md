# Recette : prix, taux, mesures (`decimal`)

`decimal(s)`, `s` de 1 à 9 : nombre exact à `s` décimales, jamais un flottant.

```sql
table articles (
  id id primary key,
  name text not null,
  price decimal(2) not null,
  rate decimal(4) not null default 0.2,
  stock int not null default 1
);

view by_price(lo decimal(2) = 0, hi decimal(2) = 1000000) as
  select a.id, a.name, a.price,
         round(a.price * a.rate, 2) as tax,
         a.price * a.stock as value
  from articles a
  where a.price between :lo and :hi
  order by a.price, a.id page 20 scan (articles);
policy by_price: public;

view totals() returns one as
  select sum(a.price) as total, round(sum(a.price) / count(*), 2) as mean
  from articles a scan (articles);
policy totals: public;

action reprice(article_id id, price decimal(2)) as
begin
  check :price >= 0 else 'price_negative';
  update articles set price = :price where id = :article_id;
end;
policy reprice: authenticated unscoped (articles);
```

- Entrée (formulaire, requête, JSON, CSV) : `12.5`, `-0.05` ; ni exposant, ni espace, ni virgule. Plus de `s` décimales : `invalid_param`, jamais d'arrondi. JSON : `"12.50"` ou `12.5`.
- Sortie : toujours `s` décimales (`12.50`) ; en JSON un nombre écrit à la lettre, jamais par un flottant (`"price":12.50`). Chaîne voulue, ou plus de 15 chiffres significatifs pour un client JavaScript : `a.price || '' as price`. Gabarit : `{{a.price}}`, `{{#if a.price == 0}}`.
- Littéral : `9.99` ; il prend l'échelle attendue (`default 0`, `price + 1`).
- `+ -`, comparaisons, `between` : même échelle, ou un `int`. `decimal * int` garde l'échelle ; `decimal * decimal` additionne les échelles (9 au plus).
- `round(x, n)` change d'échelle, au plus proche, moitié loin de zéro ; `round(x, 0)` est un `int`. Échelles différentes : E0205, passe par `round`.
- Division : seulement `round(a / b, n)`, entre décimaux ou `int`. `/` nu et `%` sont refusés.
- `sum`, `min`, `max` gardent l'échelle. Tri, index et curseur comme un `int`.
- `a || x` donne `12.50`. Codes : `overflow`, `division_by_zero`.
- Migration : changer d'échelle est refusé ; ajoute une colonne.
