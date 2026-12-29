# Recipe: multiple choice and reference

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

- `ui="multiselect"`: tags removable by keyboard, native list without script; `json = null` receives the chosen `id`s (`[3,8]`, no duplicates, ≤ 1,000; E0409).
- `ui="reference <view>"`: a `text` read by `matches`, `id` then a non-`null` `label`, `limit` ≤ 50, under its policy. The received `id` can be forged: the action rechecks it (`check exists`), else E0524. Without script: the `<option>`s written.
- Texts: page language (E0518); outside `lingot-live` (E0517). Under `ui="form"`, raise `[ui] max_js_bytes` (E0521).
