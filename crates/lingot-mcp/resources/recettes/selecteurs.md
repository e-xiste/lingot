# Recette : choix multiple et référence par recherche

```lingot
view find_clients(q text = null) as
  select c.id, c.name as label from clients c
  where c.owner = session.user_id and matches(c.name, c.email, :q)
  order by rank desc, c.id desc limit 10;
policy find_clients: authenticated;
action set_labels(deal id, labels json = null) as
begin
  delete from deal_labels where deal_id = :deal and owner = session.user_id;
  insert into deal_labels (owner, deal_id, label_id)
    select session.user_id, d.id, l.id from json_each(:labels, '') e
    join labels l on l.id = json_id(e.value, '')
    join deals d on d.id = :deal
    where l.owner = session.user_id and d.owner = session.user_id;
end;
```

```html
<select multiple ui="multiselect" name="labels" data-multiselect-labels="Remove|No match|1 match|# matches">
  {{#each labels.rows as l}}{{#if l.chosen}}<option value="{{l.id}}" selected>{{l.name}}</option>{{else}}<option value="{{l.id}}">{{l.name}}</option>{{/if}}{{/each}}
</select>
<select ui="reference find_clients" name="client_id" required data-reference-labels="No match|1 match|# matches|Search failed">
  {{#if deal.client_id}}<option value="{{deal.client_id}}" selected>{{deal.client_name}}</option>{{else}}<option value="">Search a client</option>{{/if}}
</select>
```

- `<select multiple>` : paramètre `json = null`, la liste des `id` choisis (`[3,8]`), `null` sans choix ; autre chose qu'un identifiant : `invalid_param` (E0507).
- `ui="multiselect"` : étiquettes retirables au clavier, filtre qui annonce ses résultats. Sans script : la liste native.
- `ui="reference <vue>"` : la vue a un paramètre `text` lu par `matches`, sélectionne `id` puis `label`, `limit` ≤ 50 (E0524). Le module lit `GET /_lingot/ui/reference/<vue>?q=` sous la règle de la vue ; l'action reçoit un `id`, à vérifier comme tout `id`. Sans script : les `<option>` écrites.
- Textes dans la langue de la page (E0518) ; hors `lingot-live` (E0517).
