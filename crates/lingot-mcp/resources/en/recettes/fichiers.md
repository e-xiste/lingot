# Recipe: uploaded files

```toml
[uploads]
max_file_bytes = 2097152 # default 2 MiB, 4 GiB at most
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

- `file_type` reads the start of the content, never the name: `'pdf'`, `'png'`, `'jpeg'`, `'gif'`, `'webp'`, otherwise `null`. `file_name`: display name.
- A `file` is written only from the parameter (`values`, `set doc = :doc`) and read only by these functions, `f is [not] null`, or alone in a `returns one` view served by `download`. Refused: E0219.
- The field is an `<input type="file">`, without `multiple` or `enctype`. Empty: the parameter's default, otherwise `invalid_param`. Too big: back to the form, `file_too_large`. 413 beyond `max_request_bytes`.
- `download`: the view's policy (login, 403, 404). Content: recipe `stockage`. No `schedule`. `expose`: each `file` is `= null`, absent from the API.
