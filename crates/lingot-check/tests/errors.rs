//! Pour chaque code d'erreur, une source fautive minimale le déclenche
//! (critère du jalon 3). Chaque erreur porte une correction.

use lingot_check::{SourceSet, catalog::CATALOG, check};

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/notes.redb\"\n";

const BASE: &str = "
enum color ('red', 'blue');
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  color color not null default 'red',
  pinned bool not null default false,
  due date
);
view my_notes() as
  select n.id, n.title, n.color from notes n where n.owner = session.user_id order by n.title, n.id limit 100;
policy my_notes: authenticated;
action add_note(title text) as
begin
  insert into notes (owner, title) values (session.user_id, :title);
end;
policy add_note: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () load notes = my_notes() render \"home.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
const HOME: &str = "{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}<form lingot-action=\"add_note\"><input name=\"title\"></form>";

fn app(extra: &str, home: &str, toml: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into()), ("home.html".into(), home.into())],
    }
}

fn codes(extra: &str, home: &str, toml: &str) -> Vec<&'static str> {
    let res = check(&app(extra, home, toml));
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(!e.message.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
        assert!(!e.file.is_empty(), "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.iter().map(|e| e.code).collect()
}

#[test]
fn base_app_is_valid() {
    let res = check(&app("", HOME, TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert!(res.program.is_some());
}

/// (code, source ajoutée, gabarit home.html, lingot.toml)
fn cases() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let v = "view v() as select n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;";
    let _ = v;
    vec![
        // Syntaxe : les cas détaillés sont dans lingot-syntax ; on vérifie ici qu'ils remontent.
        ("E0101", "view v( as select;", HOME, TOML),
        ("E0102", "create table t (id id primary key);", HOME, TOML),
        ("E0103", "table Things (id id primary key);", HOME, TOML),
        ("E0104", "table auth_things (id id primary key);", HOME, TOML),
        ("E0105", "enum e ('a);", HOME, TOML),
        (
            "E0110",
            "view v() as select distinct n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        ("E0120", "", "{{#if notes}}x", TOML),
        ("E0130", "", HOME, "name = \"notes\"\ncolour = \"red\"\n"),
        ("E0130", "", HOME, "[server]\nport = 8080\n"),
        (
            "E0201",
            "view v() as select t.id from nope t where t.id = 1 limit 1; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0201",
            "view v() as select x.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0202",
            "view v() as select n.nope from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0203",
            "view v() as select n.id from notes n where n.id = :x limit 1; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0204",
            "view v() as select n.id from notes n where n.owner = session.user_id and foo(n.id) limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0204",
            "view v() as select n.id from notes n where n.owner = session.user_id and length(n.title, 1) = 2 limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0205",
            "view v() as select n.id from notes n where n.owner = session.user_id and n.title = 1 limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0205",
            "view v() as select n.id from notes n where n.owner = session.user_id and n.color = 'green' limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0205",
            "view v() as select n.id from notes n where n.owner = session.user_id and n.due = null limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0205",
            "action a(t text = null) as begin insert into notes (owner, title) values (session.user_id, :t); end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0205",
            "action a(t text) as begin insert into notes (owner, title) values (session.user_id, :t); end; policy a: public;",
            HOME,
            TOML,
        ),
        (
            "E0206",
            "view v() as select lower(n.title) from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0207",
            "view my_notes() as select n.id from notes n where n.owner = session.user_id limit 1;",
            HOME,
            TOML,
        ),
        (
            "E0207",
            "view v() as select n.id, n.title as id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        ("E0207", "table notes (id id primary key);", HOME, TOML),
        ("E0208", "table t (id id primary key, x varchar);", HOME, TOML),
        ("E0209", "table t (x int);", HOME, TOML),
        (
            "E0209",
            "table t (id id primary key, n id references notes(title) on delete cascade);",
            HOME,
            TOML,
        ),
        (
            "E0210",
            "view v() as select title from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0211",
            "page \"/x\" () load notes = nope() render \"home.html\";",
            HOME,
            TOML,
        ),
        ("E0211", "expose view nope as get \"/api/nope\";", HOME, TOML),
        (
            "E0212",
            "page \"/x\" () load notes = my_notes(zzz => 1) render \"home.html\";",
            HOME,
            TOML,
        ),
        (
            "E0212",
            "view one(id id) returns one as select n.id from notes n where n.id = :id; policy one: public; page \"/x\" () load notes = my_notes() load o = one() render \"home.html\";",
            HOME,
            TOML,
        ),
        ("E0213", "predicate p(a id) as p(:a);", HOME, TOML),
        (
            "E0214",
            "view v() as select n.title, count(*) as c from notes n where n.owner = session.user_id limit 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0214",
            "view v() as select n.id from notes n where n.owner = session.user_id and count(*) > 1 limit 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0215",
            "table t (id id primary key, d date default now());",
            HOME,
            TOML,
        ),
        (
            "E0215",
            "view v(a int = now()) as select n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0216",
            "action a() as begin insert into notes (id, owner, title) values (1, session.user_id, 'x'); end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0216",
            "action a() as begin insert into notes (owner) values (session.user_id); end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0216",
            "action a() as begin return 1 as x; delete from notes where id = 1; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0216",
            "action a() as begin delete from auth_user where id = session.user_id; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0301",
            "view v() as select n.id from notes n where n.owner = session.user_id limit 1;",
            HOME,
            TOML,
        ),
        (
            "E0301",
            "action a() as begin delete from notes where id = 1; end;",
            HOME,
            TOML,
        ),
        ("E0302", "policy my_notes: public;", HOME, TOML),
        ("E0303", "policy nope: public;", HOME, TOML),
        ("E0303", "policy auth_login: authenticated;", HOME, TOML),
        (
            "E0401",
            "view v() as select n.id from notes n where n.due > today() limit 10; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0401",
            "view v() as select n.id from notes n limit 10; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0401",
            "view v() as select n.id from notes n where n.owner = session.user_id or n.pinned = true limit 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0401",
            "action a() as begin delete from notes where pinned = true; end; policy a: public;",
            HOME,
            TOML,
        ),
        (
            "E0401",
            "view v() as select n.id, u.email from notes n join auth_user u on u.email <> n.title where n.owner = session.user_id limit 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0402",
            "view v() as select n.id from notes n where n.owner = session.user_id; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0402",
            "view v() as select n.id from notes n where n.owner = session.user_id limit 5000; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0403",
            "view v() as select n.id from notes n join auth_user u on u.id = n.owner where n.owner = session.user_id order by u.email, n.id page 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0403",
            "view v() as select n.id from notes n where n.owner = session.user_id order by n.title page 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0403",
            "view v() as select n.id from notes n where n.owner = session.user_id page 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0404",
            "view v() as select u.id, array(select n.id from notes n where n.owner = u.id order by n.id) as notes from auth_user u where u.id = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0404",
            "view v() as select u.id, array(select n.id from notes n where n.owner = session.user_id order by n.id limit 5) as notes from auth_user u where u.id = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0405",
            "view v() returns one as select n.id from notes n where n.owner = session.user_id; policy v: authenticated;",
            HOME,
            TOML,
        ),
        ("E0501", "", "<p onclick=\"x()\">a</p>", TOML),
        (
            "E0502",
            "",
            "{{#each notes.rows as n}}<a href=\"{{n.title}}\">x</a>{{/each}}",
            TOML,
        ),
        (
            "E0503",
            "",
            "<form lingot-action=\"add_note\"><input name=\"title\"><input name=\"zzz\"></form>",
            TOML,
        ),
        (
            "E0504",
            "",
            "<form lingot-action=\"add_note\"><button>go</button></form>",
            TOML,
        ),
        ("E0505", "", "{{nope.x}}", TOML),
        ("E0505", "", "{{notes.title}}", TOML),
        (
            "E0505",
            "",
            "{{#each notes.rows as n}}{{#if n.color == 'green'}}x{{/if}}{{/each}}",
            TOML,
        ),
        ("E0505", "", "{{notes.rows}}", TOML),
        ("E0506", "page \"/x\" () render \"missing.html\";", HOME, TOML),
        ("E0506", "", "{{> missing}}", TOML),
        ("E0507", "", "<form lingot-action=\"nope\"></form>", TOML),
        ("E0508", "page \"/x/{id}\" () render \"login.html\";", HOME, TOML),
        ("E0508", "page \"/\" () render \"login.html\";", HOME, TOML),
        ("E0508", "page \"/api/x\" () render \"login.html\";", HOME, TOML),
        (
            "E0508",
            "",
            HOME,
            "name = \"notes\"\n[auth]\nlogin_page = \"/signin\"\n",
        ),
        ("E0601", "expose view my_notes as get \"/notes\";", HOME, TOML),
        (
            "E0602",
            "expose view my_notes as get \"/api/notes\"; expose view my_notes as get \"/api/notes\";",
            HOME,
            TOML,
        ),
        ("E0603", "expose view my_notes as post \"/api/notes\";", HOME, TOML),
        ("E0603", "expose view my_notes as get \"/api/notes/{zzz}\";", HOME, TOML),
        ("E0603", "expose action auth_login as post \"/api/login\";", HOME, TOML),
    ]
}

#[test]
fn every_error_code_has_a_minimal_trigger() {
    let mut seen = Vec::new();
    for (code, extra, home, toml) in cases() {
        let got = codes(extra, home, toml);
        assert!(
            got.contains(&code),
            "expected {code} for:\n{extra}\n{home}\n-> got {got:?}"
        );
        seen.push(code);
    }
    for (code, _) in CATALOG {
        assert!(seen.contains(code), "no test case triggers {code}");
    }
}

#[test]
fn messages_name_the_offender() {
    let res = check(&app(
        "view v() as select n.id from notes n where n.owner = session.user_id limit 1;",
        HOME,
        TOML,
    ));
    let e = res.errors.iter().find(|e| e.code == "E0301").unwrap();
    assert_eq!(e.message, "view `v` has no policy");
    assert!(e.fix.contains("policy v:"));
    assert_eq!(e.file, "app.lingot");
    let res = check(&app("", "\n\n  {{nope.x}}", TOML));
    let e = &res.errors[0];
    assert_eq!((e.file.as_str(), e.line, e.column), ("templates/home.html", 3, 3));
    assert!(e.fix.contains("notes"));
}
