# Recette : code à usage unique, essais comptés

Un `check` refusé défait toute l'action, compteur compris. Pour compter un échec, l'action ne refuse pas : elle écrit le compteur, n'agit que si le code est bon, et dit le résultat. Le plafond est **par compte et par fenêtre** : un seul code vivant par compte, pas de nouveau code avant dix minutes, et le compteur ne revient à zéro qu'avec lui.

```sql
table codes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  order_id id references orders(id) on delete set null,
  code text not null,
  sent_at timestamp not null default now(),
  tries int not null default 0,
  unique (owner)
);

action ask_code(order_id id) as
begin
  let live = select count(*) from codes c
    where c.owner = session.user_id and c.sent_at > now() - interval '10 minutes';
  check :live = 0 else 'code_already_sent' status 409;
  let code = random_code(6);
  insert into codes (order_id, code) values (:order_id, :code)
    on conflict (owner) do update
      set order_id = excluded.order_id, code = excluded.code, sent_at = now(), tries = 0;
end;
policy ask_code: owns_order(:order_id);

action confirm(order_id id, code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'bad_code';
  let good = select count(*) from codes c
    where c.owner = session.user_id and c.order_id = :order_id and c.code = :code
      and c.sent_at > now() - interval '10 minutes' and c.tries < 5;
  update codes set tries = tries + 1 where owner = session.user_id and :good = 0;
  delete from codes where owner = session.user_id and :good = 1;
  delete from orders where id = :order_id and owner = session.user_id and :good = 1;
  return case when :good = 1 then '/orders' else '/orders/' || :order_id || '/confirm?wrong=1' end as redirect;
end;
policy confirm: authenticated;
```

- Borne : cinq essais par compte et par dix minutes, quel que soit le nombre de demandes (six chiffres : une chance sur 200 000 par fenêtre). `unique (owner)` et non `(owner, order_id)` : sinon chaque commande rouvre cinq essais. `ask_code` ne remet `tries` à 0 qu'une fois la fenêtre passée ; avant, il répond 409.
- `on delete set null`, pas `cascade` : supprimer la commande ne doit pas effacer le compteur. Un bon code supprime sa ligne : il ne sert qu'une fois, et le suivant peut être demandé.
- `random_code(n)` : `n` chiffres (4 à 12), zéros de tête gardés, même aléa que `random_token()` ; seulement `let code = random_code(6);`. Le code s'envoie par un `effect` (recette `effets`) ; une table d'historique ne le garde pas.
- `:good` vaut 0 ou 1 : chaque écriture qui suit le porte dans son `where`.
- La page lit `wrong` (`page "/orders/{order_id}/confirm" (order_id id, wrong int = null)`) et dit « code incorrect » ; par l'API, `return :good as ok;`.
- Champ : `lingot://ui/composants/inputotp`.
