# Recette : choix multiple et référence

```lingot
view find_clients(q text = null) as
  select c.id, c.name as label from clients c
  where c.owner = session.user_id and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_clients: authenticated;
action set_client(deal id, client_id id) as
begin
  check exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';
  update deals set client_id = :client_id where id = :deal and owner = session.user_id;
end;
action set_labels(deal id, labels json = null) as
begin
  delete from deal_labels where deal_id = :deal and owner = session.user_id;
  insert into deal_labels (owner, deal_id, label_id)
  select session.user_id, d.id, l.id from json_each(:labels, '') e
  join labels l on l.id = json_id(e.value, '') join deals d on d.id = :deal
  where l.owner = session.user_id and d.owner = session.user_id;
end;
```

```html
<select multiple ui="multiselect" name="labels" data-multiselect-labels="Remove|No match|1 match|# matches">
  {{#each labels.rows as l}}{{#if l.chosen}}<option value="{{l.id}}" selected>{{l.name}}</option>{{else}}<option value="{{l.id}}">{{l.name}}</option>{{/if}}{{/each}}
</select>
<select ui="reference find_clients" name="client_id" required data-reference-labels="No match|1 match|# matches|Search failed">
  {{#if deal.client_id}}<option value="{{deal.client_id}}" selected>{{deal.client_name}}</option>{{/if}}
</select>
```

- `ui="multiselect"` : étiquettes retirables au clavier, liste native sans script ; `json = null` reçoit les `id` choisis (`[3,8]`, sans doublon, ≤ 1 000 ; E0409).
- `ui="reference <vue>"` : un `text` lu par `matches`, `id` puis `label` non `null`, `limit` ≤ 50, sous sa règle. L'`id` reçu se forge : l'action relit la vue (`check exists`), sinon E0524. Sans script : les `<option>` écrites.
- Textes : langue de la page (E0518) ; hors `lingot-live` (E0517). Sous `ui="form"`, relever `[ui] max_js_bytes` (E0521).
