# Recette : une écriture qui touche beaucoup de lignes

Une action est une seule transaction : 50 000 lignes y retiendraient les autres écritures des secondes. `in batches` termine un `insert ... select`, un `update` ou un `delete` et le découpe.

```lingot
action publish(body text) as
begin
  let post_id = insert into posts (author_id, body)
                values (session.user_id, :body) returning id;
  insert into feed (owner_id, post_id)
    select f.follower_id, :post_id from follows f
    where f.followee_id = session.user_id
    on conflict do nothing
    in batches;
  return :post_id as id;
end;
```

- Les 1 000 premières lignes sont écrites dans l'action. Le reste suit après validation, par lots de 1 000 lignes au plus, entre lesquels passent les autres écritures ; il reprend après un arrêt.
- Les lots gardent les paramètres, les `let`, `session.user_id` et l'heure de l'action, et rejugent la règle à chaque lot (refusée : arrêt, `forbidden`). Ils ne traitent que les lignes qui existaient à l'action, lues à l'heure du lot.
- Plusieurs instructions `in batches` : l'une après l'autre. Supprimer une ligne aux nombreuses dépendances (100 000 suppressions en cascade au plus, sinon `too_costly`) : `delete from likes where post_id = :id in batches; delete from posts where id = :id in batches;` (chaque table dépendante d'abord), sous une règle qui contrôle `:id`.
- La requête se parcourt comme une vue `page` : ni `limit`, ni agrégat, ni tri hors index (E0902). Un `update` ne modifie pas la colonne qu'il parcourt (E0903). Vers une table à `unique` : `on conflict do nothing` (E0904). Pas de `let n =` (E0901).
- Une ligne refusée après la réponse arrête le travail : les lots faits restent. Suivi : `GET /_lingot/jobs`, arrêt : `DELETE /_lingot/jobs/batches/{id}` (opérateur).
- 100 travaux en attente par compte, 10 000 en tout : `batches_backlog`.
- Changer l'instruction clôt ses travaux. Pendant un `delete`, le reste est encore visible.
