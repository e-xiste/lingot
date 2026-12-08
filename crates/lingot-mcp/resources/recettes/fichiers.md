# Recette : fichiers téléversés

```toml
[uploads]
max_file_bytes = 2097152 # défaut 2 Mio, 32 Mio au plus
```

```sql
table scans (
  id id primary key,
  note_id id not null references notes(id) on delete cascade,
  doc file not null
);

action attach(note_id id, doc file) as
begin
  check file_type(:doc) in ('pdf', 'png', 'jpeg') else 'file_type';
  let n = select count(*) from scans s where s.note_id = :note_id;
  check :n < 3 else 'too_many';
  insert into scans (note_id, doc) values (:note_id, :doc);
end;
policy attach: owns_note(:note_id);

view note_scans(note_id id) as
  select s.id, file_name(s.doc) as name, file_size(s.doc) as bytes, file_type(s.doc) as kind
  from scans s where s.note_id = :note_id order by s.id limit 10;
policy note_scans: owns_note(:note_id);

view scan_file(id id) returns one as select s.doc from scans s where s.id = :id;
policy scan_file: exists (select 1 from scans s where s.id = :id and owns_note(s.note_id));
download "/scans/{id}" (id id) from scan_file(id => :id);
```

```html
<form lingot-action="attach">
  <input type="hidden" name="note_id" value="{{note.id}}">
  <input type="file" name="doc">
  <button>Joindre</button>
</form>
{{#each scans.rows as s}}<a href="/scans/{{s.id}}">{{s.name}}</a>{{/each}}
```

- `file_type` lit le début du contenu, jamais le nom : `'pdf'`, `'png'`, `'jpeg'`, `'gif'`, `'webp'`, sinon `null`. `file_name` : nom d'affichage.
- Un `file` ne s'écrit que depuis le paramètre (`values`, `set doc = :doc`) et ne se lit que par ces trois fonctions, ou seul dans une vue `returns one` servie par `download`. Refus : E0219.
- Le champ est un `<input type="file">`, sans `multiple` ni `enctype`. Vide : défaut du paramètre, sinon `invalid_param`. Trop gros : retour au formulaire, `file_too_large`. 413 au-delà de `max_request_bytes`.
- `download` : règle de la vue (connexion, 403, 404). Le contenu disparaît avec sa ligne. Pas de `schedule`. `expose` : chaque `file` est `= null`, absent de l'API.
