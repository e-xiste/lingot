# Recette : code à usage unique, essais comptés

Un `check` refusé défait toute l'action, compteur compris. Pour compter un échec, l'action ne refuse pas : elle écrit le compteur, n'agit que si le code est bon, et dit le résultat.

```sql
table codes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  order_id id not null references orders(id) on delete cascade,
  code text not null,
  expires_at timestamp not null,
  tries int not null default 0,
  unique (owner, order_id)
);

action ask_code(order_id id) as
begin
  let code = random_code(6);
  insert into codes (order_id, code, expires_at) values (:order_id, :code, now() + interval '10 minutes')
    on conflict (owner, order_id) do update set code = excluded.code, expires_at = excluded.expires_at, tries = 0;
end;
policy ask_code: owns_order(:order_id);

action confirm(order_id id, code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'bad_code';
  let good = select count(*) from codes c
    where c.owner = session.user_id and c.order_id = :order_id
      and c.code = :code and c.expires_at > now() and c.tries < 5;
  update codes set tries = tries + 1
    where owner = session.user_id and order_id = :order_id and :good = 0;
  delete from orders where id = :order_id and owner = session.user_id and :good = 1;
  return case when :good = 1 then '/orders' else '/orders/' || :order_id || '/confirm?wrong=1' end as redirect;
end;
policy confirm: authenticated;
```

- `random_code(n)` : `n` chiffres (4 à 12), zéros de tête gardés, même aléa que `random_token()` ; seulement `let code = random_code(6);`. Le code s'envoie par un `effect` (recette `effets`) ; une table d'historique ne le garde pas.
- `:good` vaut 0 ou 1 : chaque écriture qui suit le porte dans son `where`. Cinq échecs, ou dix minutes : le bon code ne vaut plus rien ; `ask_code` en tire un autre et remet `tries` à 0.
- La page lit `wrong` (`page "/orders/{order_id}/confirm" (order_id id, wrong int = null)`) et dit « code incorrect » ; par l'API, `return :good as ok;`.
- Champ : `lingot://ui/composants/inputotp`.
