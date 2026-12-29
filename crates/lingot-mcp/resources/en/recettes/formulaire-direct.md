# Recipe: form without reload, autosave

```sql
table drafts (id id primary key, title text not null, version int not null default 0);
action save_draft(id id, version int, title text) as
begin
  check length(:title) between 1 and 80 else 'title_length';
  check exists (select 1 from drafts d where d.id = :id and d.version = :version) else 'stale' status 409;
  update drafts set title = :title, version = :version + 1 where id = :id;
end;
```

```html
<form ui="form autosave" lingot-action="save_draft" data-form-offline="Offline: not saved yet."
      data-form-failed="Not saved. Copy your text, reload." data-form-expired="Session expired. Copy your text, reload."
      data-form-saving="Saving…" data-form-saved="All changes saved."
      data-form-conflict="Changed elsewhere: latest version shown." data-form-kept="Your text, not saved:">
  <input type="hidden" name="id" value="{{draft.id}}">
  <input type="hidden" name="version" value="{{draft.version}}">
  <label ui="label">Title <input ui="input" name="title" value="{{draft.title}}"></label>
  <small ui="error">Between 1 and 80 characters.</small>
  <button ui="button">Save now</button>
</form>
```

- `ui="form"`: sent without reload; form, `lingot-live` zones and `ui="toast"` replaced; another target page is opened. Without script: POST and 303.
- Error: field marked, input kept. Required texts (E0518): `offline`, `failed`, `expired`; optional: `gone` (404), `too-large` (413).
- When leaving a field, the browser judges a parameter's types and `check`; one `ui="error"` per field.
- `autosave`: after one second and when leaving a field; `saving`, `saved` required. The `check ... status 409` compares the version to `:version` and the `update` writes it (E0517). An action with a version, `autosave` or not: `conflict`, `kept` required; on conflict or going back: current version, input beside it.
- Inside `lingot-live`: only without a field to type in (hidden fields and buttons: like, follow, tick); the `data-form-*` texts are then optional (recipe `direct`). With a field to type in: outside the zone, even included (E0517).
