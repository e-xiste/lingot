# Recipe: prices, rates, measures (`decimal`)

`decimal(s)`, `s` from 1 to 9: an exact number with `s` decimals, never a float.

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

- Input (form, query, JSON, CSV): `12.5`, `-0.05`; no exponent, space or comma. More than `s` decimals: `invalid_param`, never rounded. JSON: `"12.50"` or `12.5`.
- Output: always `s` decimals (`12.50`); in JSON a number written literally, never through a float (`"price":12.50`). A string wanted, or more than 15 significant digits for a JavaScript client: `a.price || '' as price`. Template: `{{a.price}}`, `{{#if a.price == 0}}`.
- Literal: `9.99`; it takes the expected scale (`default 0`, `price + 1`).
- `+ -`, comparisons, `between`: same scale, or an `int`. `decimal * int` keeps the scale; `decimal * decimal` adds the scales (9 at most).
- `round(x, n)` changes the scale, to the nearest, half away from zero; `round(x, 0)` is an `int`. Different scales: E0205, go through `round`.
- Division: only `round(a / b, n)`, between decimals or `int`s. Bare `/` and `%` are refused.
- `sum`, `min`, `max` keep the scale. Sorting, index and cursor like an `int`.
- `a || x` gives `12.50`. Codes: `overflow`, `division_by_zero`.
- Migration: changing the scale is refused; add a column.
