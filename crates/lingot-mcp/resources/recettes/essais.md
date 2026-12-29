# Essais déclarés : `lingot test`

Les essais s'écrivent en Lingot, dans un `.lingot` de l'application (`tests.lingot`). `lingot check` les vérifie et le serveur les ignore. `lingot test <app> [<nom>] [--json]` les joue chacun sur une base neuve, puis l'efface. Code de sortie 1 au moindre échec.

```
test "a reader cannot edit" seed "tests/seed" as
begin
  as 'ana@example.com';
  let nb = do create_notebook(name => 'Perso') expect ok;
  let n = do create_note(notebook_id => :nb.id, title => 'Hi');
  see note(id => :n.id) expect (title = 'Hi', author.email = 'ana@example.com');
  do share(notebook_id => :nb.id, email => 'bob@example.com', role => 'reader');
  as 'bob@example.com';
  see notes(notebook_id => :nb.id) expect rows 1;
  do edit_note(note_id => :n.id, title => 'X') expect 403;
  get "/notes/{n.id}" expect 200 contains 'Hi' lacks 'Edit';
  as anonymous;
  get "/notes/{n.id}" expect 303;
end;
```

- `as '<email>'` crée le compte avant la première étape ; `as anonymous`, `as operator`.
- `at '2027-03-01T08:00:00Z'` fige l'horloge (`now()`, `today()`, `default now()`) jusqu'au `at` suivant.
- `do` passe par le chemin de `lingot try` : règle, `check`, contraintes. Le résultat est le `return` de l'action.
- `see` lit la vue sous sa règle ; `let` lie sa première ligne.
- `get` envoie une requête au serveur avec la session du compte, sans suivre les redirections.
- `expect` est suivi de : `ok`, un statut (`404`), un code (`'invalid_title'`), `rows n`, `(champ = valeur, ...)`, `contains 'texte'` ou `lacks 'texte'`. Sans attente, l'étape doit réussir. Les nombres se comparent par valeur (`12.5` vaut `12.50`).
- `seed "<dossier>"` importe des CSV au format de `lingot import`.
- Un `null` laisse le paramètre absent.
- Hors essai : un fichier envoyé, les lots suivants d'un `in batches`.

Une étape en échec affiche sa position, l'attendu et le reçu ; l'essai s'arrête à la première.
