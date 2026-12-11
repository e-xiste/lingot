# Recette : formulaire sans rechargement, sauvegarde automatique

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

- `ui="form"` : envoi sans rechargement ; formulaire, zones `lingot-live` et `ui="toast"` remplacés ; une autre page visée est ouverte. Sans script : POST et 303.
- Erreur : champ marqué, saisie gardée. Textes requis (E0518) : `offline`, `failed`, `expired` ; facultatifs : `gone` (404), `too-large` (413).
- À la sortie d'un champ, le navigateur juge types et `check` d'un paramètre ; un `ui="error"` par champ.
- `autosave` : après une seconde et à la sortie d'un champ ; `saving`, `saved` requis. Le `check ... status 409` compare la version à `:version` et l'`update` l'écrit (E0517). Action à version, `autosave` ou non : `conflict`, `kept` requis ; conflit ou retour arrière : version actuelle, saisie à côté.
- Dans `lingot-live` : seulement sans champ à saisir (champs cachés et boutons : aimer, suivre, cocher) ; les textes `data-form-*` sont alors facultatifs (recette `direct`). Avec un champ à saisir : hors de la zone, même inclus (E0517).
