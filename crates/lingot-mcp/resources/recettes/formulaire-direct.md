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
<form ui="form autosave" lingot-action="save_draft" data-form-offline="Not saved: you seem offline."
      data-form-saving="Saving…" data-form-saved="All changes saved."
      data-form-conflict="Changed in another window. Reload to see it.">
  <input type="hidden" name="id" value="{{draft.id}}">
  <input type="hidden" name="version" value="{{draft.version}}">
  <label ui="label">Title <input ui="input" name="title" value="{{draft.title}}"></label>
  <small ui="error">Between 1 and 80 characters.</small>
  <button ui="button">Save now</button>
</form>
```

- `ui="form"` sur un `<form lingot-action>` : envoi sans rechargement, le formulaire et les zones `lingot-live` de la page remplacés, la notification `ui="toast"` montrée ; une autre page visée (`lingot-then`, `redirect`) est ouverte. Sans script : POST et 303.
- Erreur : champ marqué, saisie gardée, focus sur lui. Hors ligne : `data-form-offline` (E0518 sans lui). Pas de double envoi.
- À la sortie d'un champ, le navigateur juge les types et `check` d'un paramètre (`length`, bornes, `only`) et montre le `ui="error"` du champ : écris un texte qui vaut pour toute erreur du champ. Le serveur reste juge.
- `autosave` : une seconde après la frappe et à la sortie d'un champ ; textes `data-form-saving`, `-saved`, `-conflict` (E0518). L'action a un `check ... status 409` sur une version (E0517) : un conflit est montré, rien n'est écrasé.
- Pas dans une zone `lingot-live` (E0517). `{{t '...'}}` pour les textes traduits.
