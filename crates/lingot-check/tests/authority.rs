//! Tables d'autorité (7 décembre 2026, après le rapport n° 33) : une règle
//! ne s'appuie, pour lier une ligne à l'utilisateur, que sur des colonnes de
//! confiance, c'est-à-dire des colonnes que chaque écriture de l'application
//! remplit d'une valeur contrôlée (`crates/lingot-check/src/authority.rs`).

use lingot_check::report::{access_json, access_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"auth\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null,
  parent id references lists(id) on delete set null
);
table entries (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  ref text not null,
  val text,
  unique (list_id, ref)
);
table books (id id primary key, name text not null);
table members (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (book_id, user_id)
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null
);
page \"/login\" () render \"login.html\";

-- Le carnet appartient à qui le crée.
action new_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  insert into members (book_id, user_id) values (:b, session.user_id);
  return :b as id;
end;
policy new_book: authenticated;
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    }
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn refused(extra: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("no {code} with {part:?}: {:#?}", res.errors))
        .clone()
}

/// Chacun choisit librement le parent de sa liste.
const NEW_LIST: &str = "
action new_list(name text, parent id = null) as
begin
  insert into lists (name, parent) values (:name, :parent);
end;
policy new_list: authenticated;
";

/// Le testeur (rapport n° 33, question ouverte ; variantes
/// `u_entries_parent`, `u_entries_selfmember_param`) : une liste à soi dont
/// `parent` désigne la liste d'un autre « contrôlait » cette liste.
#[test]
fn a_column_any_user_writes_controls_nothing() {
    let by_parent =
        "policy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id);";
    for body in [
        "update entries set val = :val where list_id = :list_id and ref = :ref;",
        "delete from entries where list_id = :list_id;",
        "insert into entries (list_id, ref, val) values (:list_id, :ref, :val) on conflict (list_id, ref) do update set val = excluded.val;",
    ] {
        let src =
            format!("{NEW_LIST}\naction a(list_id id, ref text, val text) as\nbegin\n  {body}\nend;\n{by_parent}");
        let e = refused(&src, "E0305", "`entries`");
        // L'erreur nomme la colonne, l'action et la ligne qui l'écartent, et
        // propose de contrôler cette écriture.
        assert!(e.message.contains("`lists.parent`"), "{e:?}");
        assert!(e.message.contains("action `new_list` (app.lingot:"), "{e:?}");
        assert!(e.message.contains("writes `:parent` into `lists.parent`"), "{e:?}");
        assert!(
            e.fix.contains(
                "in action `new_list`, check the value written into `lists.parent`: for example `policy new_list: exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id);`"
            ),
            "{e:?}"
        );
        // La correction appliquée : `parent` devient de confiance.
        let fixed = src.replace(
            "policy new_list: authenticated;",
            "policy new_list: :parent is null or exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id);",
        );
        // `:parent is null or ...` : une branche ne contrôle rien, la règle non
        // plus ; il faut deux actions, ou une règle qui contrôle toujours.
        refused(&fixed, "E0305", "`entries`");
        let fixed = src.replace(
            "policy new_list: authenticated;",
            "policy new_list: exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id);",
        );
        ok(&fixed);
    }
    // La table écrite elle-même : chacun range une entrée dans n'importe
    // quelle liste (`put_entry`), elle ne prouve rien.
    let put = "action put_entry(list_id id, ref text) as\nbegin\n  insert into entries (list_id, ref) values (:list_id, :ref);\nend;\npolicy put_entry: authenticated;";
    let selfm = format!(
        "{put}\naction a(list_id id, ref text, val text) as\nbegin\n  update entries set val = :val where list_id = :list_id and ref = :ref;\nend;\npolicy a: exists (select 1 from entries z where z.list_id = :list_id and z.owner = session.user_id);"
    );
    let e = refused(&selfm, "E0305", "`entries`");
    assert!(
        e.message.contains("`entries.list_id`") && e.message.contains("`put_entry`"),
        "{e:?}"
    );
}

#[test]
fn the_owner_adds_a_member_and_the_table_keeps_its_authority() {
    // `invite` : seul un membre ajoute un compte, à un carnet qu'il contrôle
    // déjà. Le compte écrit (`:who`) est un autre : admis, la ligne est
    // ancrée par `book_id`, contrôlé.
    let invite = "action invite(book_id id, who id) as\nbegin\n  insert into members (book_id, user_id) values (:book_id, :who);\nend;\npolicy invite: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);";
    let edit = "action edit(book_id id, title text) as\nbegin\n  update notes set title = :title where book_id = :book_id;\nend;\npolicy edit: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);";
    let p = ok(&format!("{invite}\n{edit}"));
    let text = access_text(&p);
    assert!(
        text.contains("authority (columns a policy may tie a row to the user through)"),
        "{text}"
    );
    assert!(text.contains("members.book_id, members.user_id"), "{text}");
    assert!(!text.contains("columns a policy cannot rely on"), "{text}");
    // Le cycle (`members` justifiée par `members`) est admis : plus grand
    // point fixe, juste par récurrence sur l'histoire de la base (la première
    // ligne d'un carnet vient de `new_book`, qui le crée).
    let json = access_json(&p);
    assert!(
        json.contains("{\"name\":\"members.book_id\",\"kind\":\"authority\",\"trusted\":true}"),
        "{json}"
    );
}

#[test]
fn a_member_added_by_anyone_makes_the_table_untrusted() {
    // Un non-propriétaire s'inscrit lui-même dans n'importe quel carnet.
    let join = "action enter(book_id id) as\nbegin\n  insert into members (book_id, user_id) values (:book_id, session.user_id);\nend;\npolicy enter: authenticated;";
    let edit = "action edit(book_id id, title text) as\nbegin\n  update notes set title = :title where book_id = :book_id;\nend;\npolicy edit: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);";
    let e = refused(&format!("{join}\n{edit}"), "E0305", "`notes`");
    assert!(
        e.message.contains("`members.book_id`") && e.message.contains("action `enter`"),
        "{e:?}"
    );
    // Un membre écrit un autre compte dans un carnet qu'il ne contrôle pas :
    // `members.user_id` (et `book_id`) sont écartés.
    let add = "action add(book_id id, who id) as\nbegin\n  insert into members (book_id, user_id) values (:book_id, :who);\nend;\npolicy add: authenticated;";
    let res = check(&app(&format!("{add}\n{edit}")));
    assert!(res.program.is_none());
    // Sans la règle qui s'y appuie, l'application compile ; `lingot access`
    // signale les colonnes écartées et l'écriture qui les écarte.
    let p = ok(add);
    let text = access_text(&p);
    assert!(
        text.contains(
            "columns a policy cannot rely on, written freely (see `authority`): members.book_id, members.user_id"
        ),
        "{text}"
    );
    assert!(
        text.contains("not trusted: members.book_id: action `add` (app.lingot:"),
        "{text}"
    );
    assert!(access_json(&p).contains("\"name\":\"members.user_id\",\"kind\":\"authority\",\"trusted\":false,\"why\":"));
    // Un membre qui cède sa place à un autre compte : la ligne n'est désignée
    // que par son compte, rien n'ancre la nouvelle valeur.
    let cede = "action cede(book_id id, who id) as\nbegin\n  update members set user_id = :who where book_id = :book_id and user_id = session.user_id;\nend;\npolicy cede: authenticated;";
    let p = ok(cede);
    assert!(access_text(&p).contains("not trusted: members.user_id: action `cede`"));
    // Le même changement fait par un membre du carnet (la règle contrôle
    // `book_id`) : écarte aussi la table depuis le rapport n° 36 (MA,
    // changement de règle délibéré du 7 décembre 2026). Réattribuer une
    // ligne existante n'est jamais une preuve : une lectrice donnait ainsi
    // la ligne du propriétaire à un complice.
    let swap = "action swap(book_id id, who id) as\nbegin\n  update members set user_id = :who where book_id = :book_id;\nend;\npolicy swap: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);";
    // Sa propre règle s'appuie sur `members` : refusée, l'erreur nomme
    // l'écriture.
    let e = refused(swap, "E0305", "`members`");
    assert!(
        e.message.contains("action `swap` (app.lingot:")
            && e.message
                .contains("an `update` that gives a row to another account proves nothing"),
        "{e:?}"
    );
    // `session.user_id` reste admis : le membre ne s'attribue que lui-même.
    let me = swap.replace("set user_id = :who", "set user_id = session.user_id");
    assert!(!access_text(&ok(&me)).contains("not trusted: members"));
}

#[test]
fn an_operator_write_keeps_the_column_and_unscoped_drops_it() {
    // `operator` (et `lingot import`) écrit ce qu'il veut : l'auteur en
    // répond, la colonne reste de confiance.
    let op = "action op_move(id id, parent id) as\nbegin\n  update lists set parent = :parent where id = :id;\nend;\npolicy op_move: operator;";
    let rule = "action a(list_id id, val text) as\nbegin\n  update entries set val = :val where list_id = :list_id;\nend;\npolicy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id);";
    ok(&format!("{op}\n{rule}"));
    // La même écriture sous `unscoped (lists)` : la ligne n'est pas
    // contrôlée, ce qu'on y écrit non plus.
    let unscoped = "action move(id id, parent id) as\nbegin\n  update lists set parent = :parent where id = :id;\nend;\npolicy move: exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id) unscoped (lists);";
    let e = refused(&format!("{unscoped}\n{rule}"), "E0305", "`entries`");
    assert!(e.message.contains("under `unscoped (lists)`"), "{e:?}");
    // Un `insert` dans une action qui porte `unscoped` est jugé comme tout
    // `insert` : la dérogation ne vise que les `update` et `delete` (ici le
    // nom d'un carnet partagé).
    let ins = "action child(parent id, book id) as\nbegin\n  insert into lists (name, parent) values ('c', :parent);\n  update books set name = 'x' where id = :book;\nend;\npolicy child: exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id) unscoped (books);";
    ok(&format!("{ins}\n{rule}"));
}

#[test]
fn a_feed_is_tied_again_through_a_trusted_table_of_members() {
    // E0409 et le cas (E) de l'upsert : un `exists` corrélé sur la clé, sur
    // une table de membres de confiance, lie.
    let ingest = "action feed(doc json = null) as\nbegin\n  insert into notes (book_id, title) select x.id, coalesce(json_text(e.value, '/t'), '') from json_each(:doc, '') e join books x on x.id = json_id(e.value, '/b') where exists (select 1 from members m where m.book_id = x.id and m.user_id = session.user_id);\nend;\npolicy feed: authenticated;";
    ok(ingest);
    // Corrélé sur une autre colonne que la clé : rien.
    let other = ingest.replace("m.book_id = x.id", "m.id = x.id");
    let res = check(&app(&other));
    assert!(res.program.is_none());
    // Une écriture libre de `members` : refusé, l'erreur la nomme.
    let join = "action enter(book_id id) as\nbegin\n  insert into members (book_id, user_id) values (:book_id, session.user_id);\nend;\npolicy enter: authenticated;";
    let e = refused(&format!("{ingest}\n{join}"), "E0409", "rows of `books`");
    assert!(
        e.message.contains("`members.book_id`") && e.message.contains("action `enter`"),
        "{e:?}"
    );
    assert!(e.fix.starts_with("control every write of `members.book_id`"), "{e:?}");
}
