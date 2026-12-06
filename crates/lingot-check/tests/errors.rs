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
        ..Default::default()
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
        ("E0106", Box::leak(format!("view v() as select n.id from notes n where n.owner = session.user_id and {}n.pinned = true{} limit 1; policy v: authenticated;", "(".repeat(40), ")".repeat(40)).into_boxed_str()), HOME, TOML),
        ("E0106", Box::leak(format!("view v() as select n.id from notes n where n.owner = session.user_id{} limit 1; policy v: authenticated;", " and n.pinned = true".repeat(1200)).into_boxed_str()), HOME, TOML),
        ("E0106", "", Box::leak(format!("{}x{}", "{{#if notes.rows}}".repeat(40), "{{/if}}".repeat(40)).into_boxed_str()), TOML),
        ("E0105", "/* note */ enum e ('a');", HOME, TOML),
        ("E0110", "view v() as select n.id from notes n where n.owner = session.user_id and n.due > today() / 7 limit 1; policy v: authenticated;", HOME, TOML),
        ("E0101", "view v(a id) as select n.id from notes n where n.id = $1 limit 1; policy v: public;", HOME, TOML),
        ("E0101", "policy my_notes2: public or authenticated;", HOME, TOML),
        ("E0120", "", "{{#if notes.rows}}a{{else if notes.rows}}b{{/if}}", TOML),
        ("E0120", "", "{{#if (eq notes.next_cursor 'x')}}a{{/if}}", TOML),
        ("E0304", "view v(a id) as select n.id from notes n where n.id = :a limit 1; policy v: :a = :a;", HOME, TOML),
        ("E0304", "view v(a id) as select n.id from notes n where n.id = :a limit 1; policy v: exists (select 1 from notes x where x.id = :a);", HOME, TOML),
        ("E0305", "action a(note_id id) as begin delete from notes where id = :note_id; end; policy a: authenticated;", HOME, TOML),
        ("E0305", "predicate mine(n id) as exists (select 1 from notes x where x.id = :n and x.owner = session.user_id); action a(a id, b id) as begin update notes set pinned = true where id = :b; end; policy a: mine(:a);", HOME, TOML),
        ("E0402", "view v() as select n.id from notes n where n.owner = session.user_id order by n.id limit 10 page 5; policy v: authenticated;", HOME, TOML),
        ("E0501", "", "<meta http-equiv=\"refresh\" content=\"0;url={{params.x}}\">", TOML),
        ("E0502", "", "{{#each notes.rows as n}}<svg><a xlink:href=\"{{n.title}}\">x</a></svg>{{/each}}", TOML),
        ("E0502", "", "<svg><a xlink:href=\"javascript:1\">x</a></svg>", TOML),
        ("E0601", "expose view my_notes as get \"/api/../notes\";", HOME, TOML),
        ("E0603", "view o(a id = null) as select n.id from notes n where n.owner = session.user_id and (:a is null or n.id = :a) limit 5; policy o: authenticated; expose view o as get \"/api/o/{a}\";", HOME, TOML),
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
    // E0107 (fichier illisible) a son propre test : il ne vient pas d'une source.
    seen.push("E0107");
    // E0108 et E0509 (fichiers statiques) aussi : voir `static_files_are_checked`.
    seen.extend(["E0108", "E0509"]);
    for (code, _) in CATALOG {
        assert!(seen.contains(code), "no test case triggers {code}");
    }
}

#[test]
fn unreadable_file_is_a_diagnostic() {
    let mut src = app("", HOME, TOML);
    src.unreadable
        .push(("views.lingot".into(), "stream did not contain valid UTF-8".into()));
    let res = check(&src);
    assert_eq!(res.errors[0].code, "E0107");
    assert_eq!(res.errors[0].file, "views.lingot");
    assert!(res.program.is_none());
}

/// Régressions relevées par l'agent testeur (rapport n°1).
#[test]
fn tester_report_regressions() {
    // Une inégalité sur `id` reste un filtre du plan.
    let res = check(&app(
        "table marks (id id primary key, note_id id not null references notes(id) on delete cascade);
         view v() as select n.id, m.id as mark from notes n join marks m on m.note_id = n.id where n.owner = session.user_id and m.id > n.id limit 10;
         policy v: authenticated;",
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let plan = lingot_check::report::explain(&p, "v").unwrap().plan.join("\n");
    assert!(plan.contains("Filter marks.id > notes.id"), "{plan}");
    // Une déclaration en erreur de syntaxe ne provoque pas d'erreur de règle en cascade.
    let got = codes("view v( as select; policy v: authenticated;", HOME, TOML);
    assert_eq!(got, ["E0101"]);
    // Un `insert ... select` fautif ne dit pas que ses colonnes manquent de valeur.
    let got = codes(
        "action a() as begin insert into notes (owner, title) select n.owner, n.title from notes n; end; policy a: authenticated;",
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0401"]);
    // Les écritures de la session elle-même sont couvertes.
    let got = codes(
        "action a() as begin delete from notes where owner = session.user_id; end; policy a: authenticated;",
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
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

/// Régressions relevées par l'agent testeur (rapport n°3) : la cause seule,
/// jamais ses conséquences.
#[test]
fn consequences_of_a_broken_declaration_are_not_reported() {
    // Vue fautive (défaut non littéral) : pas de « chemin inconnu » dans le gabarit.
    let src = app("", HOME, TOML);
    let mut broken = src.clone();
    broken.files[0].1 = broken.files[0]
        .1
        .replace("view my_notes() as", "view my_notes(day date = today()) as");
    let got: Vec<_> = check(&broken).errors.iter().map(|e| e.code).collect();
    assert_eq!(got, ["E0215"]);
    // Action qui ne s'analyse pas : ni la page ni le gabarit ne la disent inconnue.
    let mut broken = src.clone();
    broken.files[0].1 = broken.files[0].1.replace(
        "insert into notes (owner, title) values (session.user_id, :title);",
        "check length(:title) / 1 > 2 else 'x';",
    );
    let got: Vec<_> = check(&broken).errors.iter().map(|e| e.code).collect();
    assert_eq!(got, ["E0110"]);
    // Un `let` en erreur : sa variable n'est pas « inconnue » ensuite.
    let got = codes(
        "action a() as begin let n = insert into notes (owner, title) values (session.user_id, 'a', 1) returning id; return :n as id; end; policy a: authenticated;",
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0216"]);
    // Une variable vraiment inconnue reste signalée.
    let got = codes(
        "action a() as begin return :n as id; end; policy a: authenticated;",
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0203"]);
    // Les erreurs de la source passent avant celles des gabarits.
    let res = check(&app(
        "view w() as select n.id from notes n limit 5; policy w: authenticated;",
        "{{nope.x}}",
        TOML,
    ));
    let files: Vec<_> = res.errors.iter().map(|e| e.file.as_str()).collect();
    assert_eq!(files.first(), Some(&"app.lingot"), "{files:?}");
    assert_eq!(files.last(), Some(&"templates/home.html"), "{files:?}");
    // Un agrégat dans `exists` est refusé au lieu d'être ignoré.
    let got = codes(
        "action a() as begin check not exists (select count(*) from notes n where n.owner = session.user_id) else 'full'; end; policy a: authenticated;",
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0214"]);
    // `request.result` n'est pas lisible dans `lingot-then`.
    let got = codes(
        "",
        "{{#each notes.rows as n}}{{n.title}}{{/each}}<form lingot-action=\"add_note\" lingot-then=\"/n/{{request.result.id}}\"><input name=\"title\"></form>",
        TOML,
    );
    assert_eq!(got, ["E0507"]);
}

/// Total par ligne : `(select <agrégat> ...)` dans la projection d'une vue.
#[test]
fn aggregate_subquery_per_row() {
    const MARKS: &str = "table marks (id id primary key, note_id id not null references notes(id) on delete cascade, weight int not null);";
    let view = |sub: &str| {
        format!(
            "{MARKS} view v() as select n.id, n.title, {sub} from notes n where n.owner = session.user_id order by n.title, n.id page 20; policy v: authenticated;"
        )
    };
    // Admise dans une vue paginée, typée et nommée par son alias.
    let res = check(&app(
        &view(
            "(select count(*) from marks m where m.note_id = n.id) as marks, (select coalesce(sum(m.weight), 0) from marks m where m.note_id = n.id) as weight",
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let plan = lingot_check::report::explain(&p, "v").unwrap().plan.join("\n");
    assert!(plan.contains("Aggregate, one sub-plan per row"), "{plan}");
    // Admise aussi à côté de colonnes simples dans un `returns one`.
    let got = codes(
        &format!(
            "{MARKS} view one(id id) returns one as select n.id, n.title, (select max(m.weight) from marks m where m.note_id = n.id) as top from notes n where n.id = :id and n.owner = session.user_id; policy one: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
    // Refus : colonne simple, deux agrégats, `limit`, sans corrélation, hors projection.
    assert_eq!(
        codes(
            &view("(select m.weight from marks m where m.note_id = n.id) as w"),
            HOME,
            TOML
        ),
        ["E0110"]
    );
    for sub in [
        "(select count(*), max(m.weight) from marks m where m.note_id = n.id) as w",
        "(select count(*) from marks m where m.note_id = n.id limit 1) as w",
    ] {
        assert_eq!(codes(&view(sub), HOME, TOML), ["E0404"], "{sub}");
    }
    let got = codes(
        &format!(
            "{MARKS} view w() as select n.id from notes n where n.owner = session.user_id and (select count(*) from marks m where m.note_id = n.id) = 0 limit 5; policy w: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0404"]);
    // Sans égalité avec la ligne externe (bornée par un paramètre seulement).
    let got = codes(
        &format!(
            "{MARKS} view u(note_id id) as select n.id, (select count(*) from marks m where m.note_id = :note_id) as w from notes n where n.owner = session.user_id order by n.title, n.id page 20; policy u: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0404"]);
    // Un agrégat dans `array` renvoie vers cette forme.
    let res = check(&app(
        &view("array(select count(*) as c from marks m where m.note_id = n.id order by m.id limit 1) as w"),
        HOME,
        TOML,
    ));
    assert!(res.errors[0].fix.contains("(select count(*)"), "{:?}", res.errors);
}

#[test]
fn timezone_is_checked() {
    let with = |tz: &str| TOML.replace("port = 8080", &format!("port = 8080\ntimezone = {tz}"));
    let res = check(&app("", HOME, &with("\"UTC\"")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert_eq!(res.program.unwrap().config.timezone, "UTC");
    assert_eq!(codes("", HOME, &with("\"Nowhere/City\"")), ["E0130"]);
    assert_eq!(codes("", HOME, &with("\"../etc/passwd\"")), ["E0130"]);
    assert_eq!(codes("", HOME, &with("1")), ["E0130"]);
}

#[test]
fn static_files_are_checked() {
    let link = |href: &str| format!("<link rel=\"stylesheet\" href=\"{href}\">{HOME}");
    let with = |statics: &[(&str, &[u8])], home: &str| {
        let mut src = app("", home, TOML);
        src.statics = statics.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
        check(&src)
    };
    // Un fichier présent et nommé en entier : servi, avec son type et son empreinte.
    let ok = with(&[("app.css", b"body{}")], &link("/static/app.css?v=2"));
    assert!(ok.errors.is_empty(), "{:#?}", ok.errors);
    let file = &ok.program.unwrap().statics[0];
    assert_eq!(
        (file.name.as_str(), file.content_type),
        ("app.css", "text/css; charset=utf-8")
    );
    assert!(file.etag.starts_with('"') && file.etag.len() == 18, "{}", file.etag);

    // Fichier absent : l'erreur nomme ceux qui existent.
    let missing = with(&[("app.css", b"")], &link("/static/style.css"));
    assert_eq!(missing.errors[0].code, "E0509");
    assert!(
        missing.errors[0].fix.contains("`/static/app.css`"),
        "{}",
        missing.errors[0].fix
    );
    assert!(missing.errors[0].file.ends_with("home.html") && missing.errors[0].line == 1);
    // URL interpolée : refusée, même si un fichier existe.
    let dynamic = with(&[("app.css", b"")], &link("/static/{{params.x}}.css"));
    assert_eq!(dynamic.errors[0].code, "E0509");

    // Ni script, ni HTML, ni nom libre, ni sous-dossier, ni fichier trop gros.
    for (name, body) in [
        ("app.js", vec![1]),
        ("page.html", vec![1]),
        ("Logo.png", vec![1]),
        ("img/", vec![]),
        ("big.png", vec![0; (2 << 20) + 1]),
    ] {
        let res = with(&[(name, &body)], HOME);
        assert_eq!(res.errors.len(), 1, "{name}: {:#?}", res.errors);
        let e = &res.errors[0];
        assert_eq!(e.code, "E0108", "{name}");
        assert!(!e.fix.is_empty() && e.file.starts_with("static/"), "{e:?}");
    }
    // Le préfixe `/static/` n'est pas une page.
    let page = check(&app("page \"/static/x\" () render \"home.html\";", HOME, TOML));
    assert!(page.errors.iter().any(|e| e.code == "E0508"), "{:#?}", page.errors);
}

#[test]
fn proxy_and_login_limit_are_checked() {
    let with = |server: &str, auth: &str| {
        TOML.replace("port = 8080", &format!("port = 8080\n{server}"))
            .replace("password_min_length = 8", &format!("password_min_length = 8\n{auth}"))
    };
    let res = check(&app("", HOME, &with("proxies = 2", "login_attempts_per_minute = 30")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let config = res.program.unwrap().config;
    assert_eq!((config.proxies, config.login_attempts_per_minute), (2, 30));
    // Défauts : aucun mandataire, dix échecs par minute.
    let config = check(&app("", HOME, TOML)).program.unwrap().config;
    assert_eq!((config.proxies, config.login_attempts_per_minute), (0, 10));
    for (server, auth) in [
        ("proxies = 5", ""),
        ("proxies = \"1\"", ""),
        ("", "login_attempts_per_minute = 0"),
    ] {
        assert_eq!(codes("", HOME, &with(server, auth)), ["E0130"], "{server} {auth}");
    }
}

// ---- Arithmétique (ajout du 6 décembre 2026) ----

const STOCK: &str = "table stock (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  qty int not null,
  price int not null,
  bonus int,
  label text not null,
  bought date,
  seen_at timestamp not null default now()
);";

fn stock_view(body: &str) -> String {
    format!("{STOCK} view v(n int, d date) as {body}; policy v: authenticated;")
}

fn plan_of(body: &str) -> String {
    let res = check(&app(&stock_view(body), HOME, TOML));
    assert!(res.errors.is_empty(), "{body}\n{:#?}", res.errors);
    lingot_check::report::explain(&res.program.unwrap(), "v")
        .unwrap()
        .plan
        .join("\n")
}

#[test]
fn arithmetic_types() {
    // Admis : int op int, date ± int, int + date, date - date.
    let got = codes(
        &stock_view(
            "select s.id, s.qty + 1 as a, s.qty - :n as b, s.qty * s.price as c, s.bought + 7 as later,
                    s.bought - :n as sooner, 7 + s.bought as also_later, s.bought - today() as age,
                    :d - '2026-01-01' as since, -s.qty as neg, -(s.qty + 1) * 2 as neg2,
                    length(s.label) * 2 as len2, coalesce(s.bonus, 0) + s.qty as with_bonus
             from stock s where s.owner = session.user_id and s.qty * 2 > :n + 1 limit 10",
        ),
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
    // Le type et la nullabilité du résultat.
    let res = check(&app(
        &stock_view(
            "select s.id, s.bought - today() as age, s.bought + 1 as next, s.qty * 2 as twice from stock s where s.owner = session.user_id limit 10",
        ),
        HOME,
        TOML,
    ));
    let p = res.program.unwrap();
    let out = &p.views[p.view("v").unwrap()].out;
    use lingot_check::ir::{ColType, Ty};
    assert_eq!(out[1].ty, Ty::Scalar(ColType::Int));
    assert_eq!(out[2].ty, Ty::Scalar(ColType::Date));
    assert_eq!(out[3].ty, Ty::Scalar(ColType::Int));
    // Refusés : tout autre mélange, avec le type nommé.
    for (expr, needle) in [
        ("s.label + 1", "`text` and `int`"),
        ("s.qty + s.label", "`int` and `text`"),
        ("s.id + 1", "`id` and `int`"),
        ("s.owner * 2", "`id` and `int`"),
        ("s.seen_at - 7", "`timestamp` and `int`"),
        ("now() - s.seen_at", "`timestamp` and `timestamp`"),
        ("s.bought + s.bought", "`date` and `date`"),
        ("s.bought * 2", "`date` and `int`"),
        ("7 - s.bought", "`int` and `date`"),
        ("s.bought - now()", "`date` and `timestamp`"),
        ("(s.qty > 1) + 1", "`bool` and `int`"),
        ("s.qty + 'a'", "`int` and `text`"),
        ("s.qty + null", "literal `null`"),
        ("null * s.qty", "literal `null`"),
        ("-s.bought", "cannot negate `date`"),
        ("-s.label", "cannot negate `text`"),
    ] {
        let res = check(&app(
            &stock_view(&format!(
                "select s.id, {expr} as x from stock s where s.owner = session.user_id limit 10"
            )),
            HOME,
            TOML,
        ));
        let got: Vec<_> = res.errors.iter().map(|e| e.code).collect();
        assert_eq!(got, ["E0205"], "{expr}");
        let e = &res.errors[0];
        assert!(e.message.contains(needle), "{expr}: {}", e.message);
        assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    }
    // Une expression sélectionnée garde l'obligation d'un nom.
    let got = codes(
        &stock_view("select s.qty + 1 from stock s where s.owner = session.user_id limit 10"),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0206"]);
    // Un opérande qui peut être nul rend le résultat nul : refusé pour une colonne `not null`.
    let got = codes(
        &format!(
            "{STOCK} action a(n int = null) as begin update stock set qty = qty + :n where owner = session.user_id; end; policy a: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0205"]);
}

#[test]
fn arithmetic_bounds_an_index_only_when_it_reads_no_column_of_the_table() {
    // Constante de la requête : borne de l'index, pas de filtre.
    let plan = plan_of(
        "select s.id from stock s where s.owner = session.user_id and s.bought >= today() - 7 order by s.bought, s.id limit 10",
    );
    assert!(
        plan.contains(
            "IndexOnlyRange stock using i/stock/owner+bought where owner = session.user_id and bought >= today() - 7"
        ),
        "{plan}"
    );
    assert!(!plan.contains("Filter"), "{plan}");
    // Deux bornes, paramètres et parenthèses ; l'arithmétique à gauche de la comparaison aussi.
    let plan = plan_of(
        "select s.id, s.qty from stock s where s.owner = session.user_id and :d - (:n + 1) * 2 < s.bought and s.bought <= :d + :n limit 10",
    );
    assert!(
        plan.contains("IndexRange stock using i/stock/owner+bought where owner = session.user_id and bought > :d - (:n + 1) * 2 and bought <= :d + :n"),
        "{plan}"
    );
    assert!(!plan.contains("Filter"), "{plan}");
    // `between` et égalité.
    let plan = plan_of(
        "select s.id from stock s where s.owner = session.user_id and s.qty between :n - 1 and :n + 1 limit 10",
    );
    assert!(plan.contains("qty >= :n - 1 and qty <= :n + 1"), "{plan}");
    assert!(!plan.contains("Filter"), "{plan}");
    let plan = plan_of("select s.id from stock s where s.owner = session.user_id and s.qty = :n * 2 limit 10");
    assert!(plan.contains("owner = session.user_id and qty = :n * 2"), "{plan}");
    assert!(!plan.contains("Filter"), "{plan}");
    // Lit une colonne de la table : filtre après la lecture, jamais une borne.
    for (cond, filter) in [
        ("s.bought + 7 >= today()", "Filter stock.bought + 7 >= today()"),
        ("s.qty >= s.price - 1", "Filter stock.qty >= stock.price - 1"),
        ("s.qty * 2 = :n", "Filter stock.qty * 2 = :n"),
    ] {
        let plan = plan_of(&format!(
            "select s.id from stock s where s.owner = session.user_id and {cond} limit 10"
        ));
        assert!(plan.contains(filter), "{plan}");
        assert!(
            plan.contains("stock using i/stock/owner where owner = session.user_id\n"),
            "{plan}"
        );
    }
    // Une arithmétique seule ne borne pas une table : parcours complet.
    assert_eq!(
        codes(
            &stock_view("select s.id from stock s where s.bought >= today() - 7 limit 10"),
            HOME,
            TOML
        ),
        ["E0401"]
    );
    assert_eq!(
        codes(
            &stock_view("select s.id from stock s where s.qty + 1 = :n limit 10"),
            HOME,
            TOML
        ),
        ["E0401"]
    );
}

#[test]
fn arithmetic_in_aggregates_actions_and_policies() {
    // Total d'un produit, y compris groupé et par ligne.
    let got = codes(
        &format!(
            "{STOCK}
             view total() returns one as select coalesce(sum(s.qty * s.price), 0) as total, max(s.qty + 1) as top, count(*) * 2 as twice from stock s where s.owner = session.user_id;
             policy total: authenticated;
             view by_label() as select s.label, sum(s.qty * s.price) + 1 as total from stock s where s.owner = session.user_id group by s.label order by s.label limit 10;
             policy by_label: authenticated;
             view per_note() as select n.id, (select coalesce(sum(s.qty * s.price), 0) from stock s where s.owner = n.owner) as total from notes n where n.owner = session.user_id limit 10;
             policy per_note: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
    // Une colonne hors du groupe reste refusée dans un calcul.
    let got = codes(
        &format!(
            "{STOCK} view g() as select s.label, s.qty + 1 as q from stock s where s.owner = session.user_id group by s.label limit 10; policy g: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0214"]);
    // Actions : `check`, `values`, `set` (qui lit la ligne mise à jour), `return`.
    let res = check(&app(
        &format!(
            "{STOCK}
             action buy(qty int, price int) as begin
               check :qty * :price <= 1000000 else 'too_expensive';
               let id = insert into stock (owner, qty, price, label, bought) values (session.user_id, :qty + 1, :price * 2, 'x', today() - 1) returning id;
               update stock set qty = qty + 1, price = price - :price, bought = bought + 7 where id = :id;
               return :qty * :price as cost;
             end;
             policy buy: authenticated;
             predicate recent(d date) as :d >= today() - 30;
             view fresh(d date) as select s.id from stock s where s.owner = session.user_id and recent(s.bought) limit 10;
             policy fresh: exists (select 1 from stock x where x.owner = session.user_id and x.bought >= :d - (2 + 1) * 7);"
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    // Le code `overflow` s'annonce là où un calcul existe, et là seulement.
    let codes_of = |n: &str| p.actions[p.action(n).unwrap()].error_codes.clone();
    assert!(codes_of("buy").contains(&"overflow".to_string()));
    assert!(!codes_of("add_note").contains(&"overflow".to_string()));
    // Le texte de la règle garde les parenthèses utiles.
    let fresh = &p.views[p.view("fresh").unwrap()];
    assert!(
        fresh.policy_text.ends_with("x.bought >= :d - (2 + 1) * 7)"),
        "{}",
        fresh.policy_text
    );
    // Un paramètre pris dans un calcul ne désigne pas la ligne que la règle a contrôlée.
    let guarded = |cond: &str| {
        codes(
            &format!(
                "{STOCK} action del(n int) as begin delete from stock where {cond}; end;
                 policy del: exists (select 1 from stock x where x.owner = session.user_id and x.qty = :n);"
            ),
            HOME,
            TOML,
        )
    };
    assert!(guarded("qty = :n").is_empty());
    assert_eq!(guarded("qty = :n + 1"), ["E0305"]);
}
