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
        ("E0110", "view v() as select n.id from notes n where n.owner = session.user_id and n.due > today() - interval '1 week' limit 1; policy v: authenticated;", HOME, TOML),
        ("E0101", "view v(a id) as select n.id from notes n where n.id = $1 limit 1; policy v: public;", HOME, TOML),
        ("E0101", "policy my_notes2: public or authenticated;", HOME, TOML),
        ("E0120", "", "{{#if notes.rows}}a{{else unless notes.rows}}b{{/if}}", TOML),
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
            "E0217",
            "action a() as begin return random_token() as t; end; policy a: public;",
            HOME,
            TOML,
        ),
        (
            "E0217",
            "action a(email text, password text) as begin let u = auth_login(lower(:email), :password); end; policy a: public;",
            HOME,
            TOML,
        ),
        (
            "E0218",
            "action a(email text, password text) as begin let u = auth_signup(:email, :password); return :password as p; end; policy a: public;",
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
        (
            "E0307",
            "action a(id id) as begin delete from notes where id = :id and owner = session.user_id; end; policy a: authenticated limit 0 per interval '1 minute';",
            HOME,
            TOML,
        ),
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
        (
            "E0406",
            "view v() as select n.id from notes n where n.owner = session.user_id order by n.id limit 10 scan (notes); policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0406",
            "action a() as begin delete from notes where pinned = true scan (notes); end; policy a: public;",
            HOME,
            TOML,
        ),
        (
            "E0407",
            "view v() as select g.value from generate_series(1, 5000) g limit 10; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0407",
            "view v() as select g.value from generate_series(1, 5) g order by g.value page 10; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0408",
            "view v(doc json) as select e.index from json_each(:doc, '/items') e limit 10; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0409",
            "table marks (id id primary key, note_id id not null references notes(id) on delete cascade); action a(doc json) as begin insert into marks (note_id) select n.id from json_each(:doc, '') e join notes n on n.id = json_id(e.value, '/note'); end; policy a: authenticated;",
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
        (
            "E0306",
            "view all_notes() as select n.id from notes n limit 10; policy all_notes: operator;",
            HOME,
            TOML,
        ),
        ("E0604", "schedule add_note every interval '1 minute';", HOME, TOML),
        (
            "E0219",
            "view v(doc file) as select n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        ("E0605", "download \"/notes/{id}/file\" (id id) from my_notes();", HOME, TOML),
        (
            "E0220",
            "view v() as select n.id, n.title as note.title.text from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0606",
            "expose action add_note as post \"/api/notes\" returns my_notes();",
            HOME,
            TOML,
        ),
        (
            "E0130",
            "",
            HOME,
            "name = \"notes\"\n[api.errors]\ntitle_length = \"bad_title\"\n",
        ),
        (
            "E0221",
            "view v(n int) as check :n > 0 else 'Bad N' select n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0222",
            "table drafts (id id primary key, note_id id not null references notes(id) on delete set null);",
            HOME,
            TOML,
        ),
        (
            "E0223",
            "table feeds (id id primary key, owner id not null references auth_user(id) on delete cascade, data json); view v() as select f.id from feeds f where f.owner = session.user_id order by f.data limit 10; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0224",
            "table drafts (id id primary key, owner id references auth_user(id) on delete cascade, body text) with history; view v(d id) as select h.kind from history(drafts) h where h.row_id = :d order by h.id page 9; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0225",
            "view v(q text) as select n.id from notes n where matches(n.title, :q) order by n.id desc page 9; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0226",
            "view v(lat decimal(6)) as select n.id from notes n where within(n.title, n.title, :lat, :lat, 5) order by n.id desc page 9; policy v: public;",
            HOME,
            TOML,
        ),
        (
            "E0510",
            "page \"/day\" (day date else 'bad_day') render \"login.html\";",
            HOME,
            TOML,
        ),
        (
            "E0510",
            "view v(day date = null else 'bad_day') as select n.id from notes n where n.owner = session.user_id limit 1; policy v: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0512",
            "",
            "{{#each notes.rows as n}}<p lingot-live>{{n.title}}</p>{{/each}}",
            TOML,
        ),
        (
            "E0512",
            "",
            "<div lingot-live><div><span lingot-live>x</span></div></div>{{#each notes.rows as n}}{{n.title}}{{/each}}",
            TOML,
        ),
        (
            "E0512",
            "",
            "<div lingot-live=\"x\">{{#each notes.rows as n}}{{n.title}}{{/each}}</div>",
            TOML,
        ),
        (
            "E0513",
            "table scans (id id primary key, owner id not null references auth_user(id) on delete cascade, doc file not null); view scan_file(id id) returns one as select s.doc from scans s where s.id = :id and s.owner = session.user_id; policy scan_file: authenticated; download \"/scans/{id}\" (id id) from scan_file(id => :id);",
            "{{#each notes.rows as n}}<img src=\"/scans/{{n.id}}\">{{/each}}",
            TOML,
        ),
        (
            "E0514",
            "",
            "<a href=\"/_lingot/oidc/acme/start\">Acme</a>",
            TOML,
        ),
        // Traductions (8 décembre 2026). E0228 (catalogues entre eux) a son
        // propre test : il lui faut des catalogues (`tests/i18n.rs`).
        (
            "E0109",
            "",
            HOME,
            "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[i18n]\nlanguages = \"en\"\n",
        ),
        ("E0227", "", "<p>{{t 'notes.title'}}</p>", TOML),
        ("E0515", "", "<a href=\"/_lingot/lang/en\">en</a>", TOML),
        (
            "E0516",
            "",
            HOME,
            "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[i18n]\nlanguages = \"en fr\"\n",
        ),
        ("E0517", "", "<button ui=\"button\">x</button>", TOML),
        ("E0518", "", "<input ui=\"input\" name=\"q\">", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        ("E0519", "", "<p class=\"font-blod\">x</p>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        ("E0520", "", HOME, "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        (
            "E0410",
            "view v() as select n.id, n.title from notes n where n.owner = session.user_id order by n.title, n.id limit 10 sort (nope); policy v: authenticated;",
            HOME,
            TOML,
        ),
        ("E0522", "", "{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}<nav ui=\"paginator notes\" aria-label=\"Pages\"><a rel=\"next\">Next</a></nav>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        // 9 décembre 2026 : une page `cache` qui porte un formulaire.
        (
            "E0523",
            "page \"/c\" () cache interval '5 minutes' render \"login.html\";",
            HOME,
            TOML,
        ),
        // 10 décembre 2026 : un champ `ui="reference"` sur une vue qui ne cherche pas.
        (
            "E0524",
            "action pin(id id) as begin update notes set pinned = true where id = :id and owner = session.user_id; end; policy pin: authenticated;",
            "<form lingot-action=\"pin\"><select ui=\"reference my_notes\" name=\"id\" data-reference-labels=\"No match|1 match|# matches|Search failed\"></select></form>",
            "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n",
        ),
        // 30 décembre 2026 : `sitemap <vue>` sans `[seo] sitemap = true`.
        (
            "E0525",
            "page \"/n/{id}\" (id id) sitemap nope render \"login.html\";",
            HOME,
            TOML,
        ),
        ("E0521", "", HOME, "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\nmax_css_bytes = 1000\n"),
        // 10 décembre 2026 : modules client et carte.
        ("E0540", "", "<div lingot-module=\"chart\">x</div>", TOML),
        ("E0542", "", "<div lingot-module=\"chart\" lingot-data=\"nope\">x</div>", TOML),
        ("E0543", "", "<div lingot-module=\"chart\" lingot-actions=\"nope\">x</div>", TOML),
        ("E0544", "", "<p lingot-module=\"chart\">x</p>", TOML),
        ("E0545", "", "<div ui=\"map\" aria-label=\"Places\" data-map-labels=\"Zoom in|Zoom out|Close|# places\"><a href=\"/\" data-lat=\"48.85\" data-lon=\"2.35\">Paris</a></div>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        ("E0546", "", "<div ui=\"map\" aria-label=\"Places\" data-map-labels=\"Zoom in|Zoom out|Close|# places\"><p>None</p></div>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        // Tranche 6 (12 décembre 2026) : un agenda sans la boucle de ses événements.
        ("E0548", "", "<div ui=\"scheduler\" lang=\"en\" aria-label=\"Agenda\" data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\"></div>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        // 14 décembre 2026 : un graphique sans la boucle de ses points.
        ("E0549", "", "<figure ui=\"chart\" lang=\"en\" aria-label=\"Notes\" data-chart-labels=\"Color|Notes|Data|No note\"></figure>", "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\n"),
        (
            "E0511",
            "view who() returns one as select u.email from auth_user u where u.id = session.user_id; policy who: authenticated; layout \"login.html\" load me = who();",
            HOME,
            TOML,
        ),
        (
            "E0607",
            "view all_notes() as select n.id, n.title from notes n order by n.title, n.id limit 100 scan (notes); policy all_notes: authenticated; expose view all_notes or my_notes as get \"/api/notes\";",
            HOME,
            TOML,
        ),
        (
            "E0607",
            "expose view my_notes or my_notes as get \"/api/notes\";",
            HOME,
            TOML,
        ),
        (
            "E0608",
            "view paged() as select n.id from notes n where n.owner = session.user_id order by n.id page 10; policy paged: authenticated; expose view paged as get \"/api/paged\" rows only;",
            HOME,
            TOML,
        ),
        ("E0701", "migrate drop table notes;", HOME, TOML),
        ("E0801", "effect ping() as get \"http://example.com/ping\";", HOME, TOML),
        (
            "E0802",
            "action nudge() as begin perform ping(); end; policy nudge: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0803",
            "view keys() as select n.id, secret('API_KEY') as k from notes n where n.owner = session.user_id limit 1; policy keys: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0901",
            "action a(t text) as begin insert into notes (owner, title) values (session.user_id, :t) in batches; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0902",
            "table archive (id id primary key, owner id not null references auth_user(id) on delete cascade, title text not null); action a() as begin insert into archive (owner, title) select n.owner, n.title from notes n where n.owner = session.user_id limit 5 in batches; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0903",
            "action a() as begin update notes set title = 'x' where owner = session.user_id and title > 'a' in batches; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E0904",
            "table tags (id id primary key, owner id not null references auth_user(id) on delete cascade, title text not null, unique (owner, title)); action a() as begin insert into tags (owner, title) select n.owner, n.title from notes n where n.owner = session.user_id in batches; end; policy a: authenticated;",
            HOME,
            TOML,
        ),
        (
            "E1001",
            "test \"t\" as begin as 'ana@example.com'; do add_note(titel => 'x'); end;",
            HOME,
            TOML,
        ),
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
    // E0228 (catalogues de messages) aussi : voir `tests/i18n.rs`.
    seen.push("E0228");
    // E0541 et E0547 (fichiers de `client/`) aussi : voir `tests/client_modules.rs`.
    seen.extend(["E0541", "E0547"]);
    // E0550 à E0554 (fonctions d'extension) demandent un module dans `ext/` :
    // voir `tests/extern.rs`.
    seen.extend(["E0550", "E0551", "E0552", "E0553", "E0554"]);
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
        "check now() > now() - interval '1 week' else 'x';",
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

/// `[auth] signups_per_minute` (contre-essai du rapport n° 28) : 300 par
/// défaut (d'abord dix, relevé pour les suites d'acceptation), de 1 à 100 000
/// depuis le 30 décembre 2026 (1 000 auparavant, un mur pour une entreprise
/// derrière un NAT ou un banc de charge ; changement de règle délibéré).
#[test]
fn signup_limit_is_checked() {
    let with = |auth: &str| TOML.replace("password_min_length = 8", &format!("password_min_length = 8\n{auth}"));
    let config = check(&app("", HOME, TOML)).program.unwrap().config;
    assert_eq!(config.signups_per_minute, 300);
    let res = check(&app("", HOME, &with("signups_per_minute = 1000")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert_eq!(res.program.unwrap().config.signups_per_minute, 1000);
    let res = check(&app(
        "",
        HOME,
        &with("signups_per_minute = 100000\nlogin_attempts_per_minute = 100000"),
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let c = res.program.unwrap().config;
    assert_eq!((c.signups_per_minute, c.login_attempts_per_minute), (100_000, 100_000));
    for auth in [
        "signups_per_minute = 0",
        "signups_per_minute = 100001",
        "login_attempts_per_minute = 100001",
        "signups_per_minute = \"10\"",
    ] {
        assert_eq!(codes("", HOME, &with(auth)), ["E0130"], "{auth}");
    }
}

/// `[auth] session_days` (issue #6) : 30 par défaut, de 1 à 400 jours ;
/// une autre valeur est refusée avec la correction.
#[test]
fn session_days_is_checked() {
    let with = |auth: &str| TOML.replace("password_min_length = 8", &format!("password_min_length = 8\n{auth}"));
    assert_eq!(check(&app("", HOME, TOML)).program.unwrap().config.session_days, 30);
    let res = check(&app("", HOME, &with("session_days = 365")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert_eq!(res.program.unwrap().config.session_days, 365);
    for auth in ["session_days = 0", "session_days = 401", "session_days = \"365\""] {
        assert_eq!(codes("", HOME, &with(auth)), ["E0130"], "{auth}");
    }
    let res = check(&app("", HOME, &with("session_days = 0")));
    assert!(res.errors[0].fix.contains("session_days = 30"), "{:#?}", res.errors);
}

/// `[auth] import_password_cost` (15 décembre 2026) : `"full"` par défaut,
/// `"reduced"` déclaré, listé par `lingot access` ; rien d'autre.
#[test]
fn import_password_cost_is_checked_and_listed() {
    let with = |auth: &str| TOML.replace("password_min_length = 8", &format!("password_min_length = 8\n{auth}"));
    let plain = check(&app("", HOME, TOML)).program.unwrap();
    assert!(!plain.config.import_reduced_cost);
    let full = check(&app("", HOME, &with("import_password_cost = \"full\"")))
        .program
        .unwrap();
    assert!(!full.config.import_reduced_cost);
    assert!(
        lingot_check::report::settings(&full)
            .iter()
            .all(|s| s.name != "[auth] import_password_cost")
    );
    let res = check(&app("", HOME, &with("import_password_cost = \"reduced\"")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert!(p.config.import_reduced_cost);
    let listed = lingot_check::report::settings(&p);
    let s = listed
        .iter()
        .find(|s| s.name == "[auth] import_password_cost")
        .expect("listed");
    assert!(
        s.value.contains("until the first successful login") && s.default == "\"full\"",
        "{s:?}"
    );
    for auth in [
        "import_password_cost = \"fast\"",
        "import_password_cost = 4",
        "import_password_cost = true",
    ] {
        let res = check(&app("", HOME, &with(auth)));
        assert_eq!(res.errors.len(), 1, "{auth}");
        assert_eq!(res.errors[0].code, "E0130");
        // La correction se recopie.
        assert!(
            res.errors[0].fix.contains("`import_password_cost = \"reduced\"`"),
            "{}",
            res.errors[0].fix
        );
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
        ("now() + s.seen_at", "`timestamp` and `timestamp`"),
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
    // Depuis le contrôle des écritures du 6 décembre 2026, `qty = :n` n'est
    // plus admis non plus : une quantité ne désigne pas une ligne (rapport
    // n° 6, cas c).
    assert_eq!(guarded("qty = :n"), ["E0305"]);
    assert_eq!(guarded("qty = :n + 1"), ["E0305"]);
}

// ---- Seconde tranche du calcul : division, modulo, durées, extract, date() ----

fn time_view(body: &str) -> String {
    format!("{STOCK} view v(n int, d date, t timestamp) as {body}; policy v: authenticated;")
}

fn time_plan(body: &str) -> String {
    let res = check(&app(&time_view(body), HOME, TOML));
    assert!(res.errors.is_empty(), "{body}\n{:#?}", res.errors);
    lingot_check::report::explain(&res.program.unwrap(), "v")
        .unwrap()
        .plan
        .join("\n")
}

/// L'unique erreur d'une source fautive.
fn one_error(extra: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra, HOME, TOML));
    assert_eq!(res.errors.len(), 1, "{extra}\n{:#?}", res.errors);
    let e = res.errors[0].clone();
    assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    e
}

#[test]
fn division_durations_and_extract_types() {
    use lingot_check::ir::{ColType, Ty};
    // Chaque combinaison admise, et le type de son résultat.
    let cases: &[(&str, ColType)] = &[
        ("s.qty / 2", ColType::Int),
        ("s.qty % :n", ColType::Int),
        ("(s.price * :n + 50) / 100", ColType::Int),
        ("s.seen_at + interval '1 hour'", ColType::Timestamp),
        ("interval '1 hour' + s.seen_at", ColType::Timestamp),
        ("s.seen_at - interval '30 minutes'", ColType::Timestamp),
        ("s.seen_at + s.qty * interval '1 minute'", ColType::Timestamp),
        ("s.seen_at + interval '1 minute' * s.qty", ColType::Timestamp),
        (
            "s.seen_at + (interval '1 hour' + interval '30 minutes' - interval '1 second')",
            ColType::Timestamp,
        ),
        ("s.bought + interval '0 seconds'", ColType::Timestamp),
        ("s.bought - interval '1 day'", ColType::Timestamp),
        ("s.bought + 1 + interval '0 seconds'", ColType::Timestamp),
        (":d + :n * interval '1 hour'", ColType::Timestamp),
        ("now() - s.seen_at >= interval '2 hours'", ColType::Bool),
        ("now() - s.seen_at = :t - s.seen_at", ColType::Bool),
        ("interval '1 day' <> 24 * interval '1 hour'", ColType::Bool),
        ("extract(epoch from now() - s.seen_at)", ColType::Int),
        ("extract(epoch from interval '90 minutes')", ColType::Int),
        ("extract(year from s.seen_at)", ColType::Int),
        ("extract(month from s.seen_at)", ColType::Int),
        ("extract(day from s.seen_at)", ColType::Int),
        ("extract(hour from s.seen_at)", ColType::Int),
        ("extract(minute from s.seen_at)", ColType::Int),
        ("extract(second from s.seen_at)", ColType::Int),
        ("extract(dow from s.seen_at)", ColType::Int),
        ("extract(epoch from s.seen_at)", ColType::Int),
        ("extract(year from s.bought)", ColType::Int),
        ("extract(month from s.bought)", ColType::Int),
        ("extract(day from s.bought)", ColType::Int),
        ("extract(dow from s.bought)", ColType::Int),
        ("extract(hour from :t) * 60 + extract(minute from :t)", ColType::Int),
        ("date(s.seen_at)", ColType::Date),
        ("date(s.seen_at + interval '1 day') - s.bought", ColType::Int),
        ("date('2026-03-29T00:30:00Z')", ColType::Date),
    ];
    let items: Vec<String> = cases
        .iter()
        .enumerate()
        .map(|(i, (e, _))| format!("{e} as c{i}"))
        .collect();
    let res = check(&app(
        &time_view(&format!(
            "select s.id, {} from stock s where s.owner = session.user_id and now() - s.seen_at < interval '1 day' limit 10",
            items.join(", ")
        )),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let out = &p.views[p.view("v").unwrap()].out;
    for (i, (e, ty)) in cases.iter().enumerate() {
        assert_eq!(out[i + 1].ty, Ty::Scalar(*ty), "{e}");
    }

    // Refusés : E0205, le message nomme les types ou le champ.
    for (expr, needle, fix) in [
        ("s.label / 2", "`/` to `text` and `int`", "two `int` values"),
        ("s.bought / 2", "`/` to `date` and `int`", "two `int` values"),
        ("s.seen_at % 2", "`%` to `timestamp` and `int`", "two `int` values"),
        ("s.id % 2", "`%` to `id` and `int`", "two `int` values"),
        ("interval '1 hour' / 2", "`/` to `interval` and `int`", "multiply"),
        (
            "interval '1 hour' % interval '1 minute'",
            "`interval` and `interval`",
            "two `int`",
        ),
        (
            "interval '1 hour' * interval '1 hour'",
            "`*` to `interval` and `interval`",
            "int * interval",
        ),
        ("s.seen_at + s.qty", "`timestamp` and `int`", ":n * interval '1 minute'"),
        (
            "s.seen_at + s.seen_at",
            "`timestamp` and `timestamp`",
            "timestamp - timestamp",
        ),
        ("s.seen_at * 2", "`timestamp` and `int`", "interval '2 hours'"),
        ("s.seen_at - s.bought", "`timestamp` and `date`", "date + interval"),
        ("s.bought - s.seen_at", "`date` and `timestamp`", "date + interval"),
        (
            "interval '1 hour' + s.bought",
            "`interval` and `date`",
            "date + interval",
        ),
        (
            "interval '1 hour' - s.seen_at",
            "`interval` and `timestamp`",
            "timestamp - interval",
        ),
        ("s.qty + interval '1 hour'", "`int` and `interval`", "int * interval"),
        ("interval '1 hour' - 1", "`interval` and `int`", "int * interval"),
        (
            "s.bought * interval '1 day'",
            "`date` and `interval`",
            "date + interval",
        ),
        (
            "s.label + interval '1 day'",
            "`text` and `interval`",
            "interval '2 hours'",
        ),
        (
            "'2026-01-01' + interval '1 day'",
            "`text` and `interval`",
            "date + interval",
        ),
        ("-interval '1 hour'", "cannot negate `interval`", "int"),
        ("interval '1 hour' + null", "literal `null`", "coalesce"),
        // Une durée ne se compare qu'à une durée.
        (
            "(now() - s.seen_at > 5)",
            "cannot compare `interval` with `int`",
            "interval '2 hours'",
        ),
        (
            "(now() - s.seen_at > '2 hours')",
            "cannot compare `interval` with `text`",
            "interval '2 hours'",
        ),
        (
            "(s.qty < interval '1 hour')",
            "cannot compare `int` with `interval`",
            "extract(epoch from",
        ),
        (
            "(s.seen_at > interval '1 hour')",
            "cannot compare `timestamp` with `interval`",
            "extract(epoch from",
        ),
        // Une durée ne sort pas d'une requête.
        ("now() - s.seen_at", "cannot return an `interval`", "extract(epoch from"),
        ("interval '1 hour'", "cannot return an `interval`", "extract(epoch from"),
        (
            "s.qty * interval '1 minute'",
            "cannot return an `interval`",
            "extract(epoch from",
        ),
        (
            "coalesce(now() - s.seen_at, interval '0 seconds')",
            "cannot return an `interval`",
            "extract(epoch from",
        ),
        (
            "coalesce(now() - s.seen_at, 0)",
            "expected `interval`, found `int`",
            "types never convert",
        ),
        (
            "coalesce(s.qty, interval '1 hour')",
            "expected `int`, found `interval`",
            "extract(epoch from",
        ),
        (
            "length(now() - s.seen_at)",
            "expected `text`, found `interval`",
            "extract(epoch from",
        ),
        // extract : champ ou type hors liste.
        (
            "extract(week from s.seen_at)",
            "no field `week` for `timestamp`",
            "`year`, `month`, `day`, `hour`, `minute`, `second`, `dow`, `epoch`",
        ),
        (
            "extract(quarter from s.bought)",
            "no field `quarter` for `date`",
            "fields of `date`: `year`, `month`, `day`, `dow`",
        ),
        (
            "extract(hour from s.bought)",
            "no field `hour` for `date`",
            "fields of `date`: `year`, `month`, `day`, `dow`",
        ),
        (
            "extract(epoch from s.bought)",
            "no field `epoch` for `date`",
            "fields of `date`",
        ),
        (
            "extract(day from now() - s.seen_at)",
            "no field `day` for `interval`",
            "fields of `interval`: `epoch`",
        ),
        ("extract(hours from s.seen_at)", "no field `hours`", "`hour`"),
        (
            "extract(year from s.qty)",
            "cannot `extract` from `int`",
            "of a `date`: `year`, `month`, `day`, `dow`",
        ),
        ("extract(year from s.label)", "cannot `extract` from `text`", "`epoch`"),
        (
            "extract(year from '2026-01-01')",
            "cannot `extract` from `text`",
            "`epoch`",
        ),
        ("extract(year from null)", "cannot `extract` from `null`", "`epoch`"),
        // date(...) : un instant seulement.
        (
            "date(s.bought)",
            "argument of `date`: expected `timestamp`, found `date`",
            "timestamp",
        ),
        (
            "date(s.qty)",
            "argument of `date`: expected `timestamp`, found `int`",
            "timestamp",
        ),
        (
            "date(now() - s.seen_at)",
            "expected `timestamp`, found `interval`",
            "extract(epoch from",
        ),
        ("date(null)", "argument of `date`", "timestamp"),
        ("date('yesterday')", "is not a timestamp", "RFC 3339"),
    ] {
        let e = one_error(&time_view(&format!(
            "select s.id, {expr} as x from stock s where s.owner = session.user_id limit 10"
        )));
        assert_eq!(e.code, "E0205", "{expr}: {e:?}");
        assert!(e.message.contains(needle), "{expr}: {}", e.message);
        assert!(e.fix.contains(fix), "{expr}: {}", e.fix);
    }
    let e = one_error(&time_view(
        "select s.id, date(s.seen_at, s.seen_at) as x from stock s where s.owner = session.user_id limit 10",
    ));
    assert_eq!((e.code, e.fix.as_str()), ("E0204", "write `date(timestamp)`"));

    // Agrégats : ni somme ni résultat d'une durée ; ses secondes, oui.
    let e = one_error(&time_view(
        "select sum(now() - s.seen_at) as x from stock s where s.owner = session.user_id limit 10",
    ));
    assert!(e.code == "E0205" && e.fix.contains("extract(epoch from"), "{e:?}");
    let e = one_error(&time_view(
        "select max(now() - s.seen_at) as x from stock s where s.owner = session.user_id limit 10",
    ));
    assert!(
        e.code == "E0205" && e.message.contains("cannot return an `interval`"),
        "{e:?}"
    );
    let got = codes(
        &time_view(
            "select s.label, extract(epoch from max(now() - s.seen_at)) as oldest, sum(extract(epoch from now() - s.seen_at)) / 60 as minutes,
                    count(*) filter (where extract(dow from s.seen_at) % 6 = 0) as weekend
             from stock s where s.owner = session.user_id group by s.label limit 10",
        ),
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
    // Une colonne hors du groupe reste refusée sous `extract` et `date`.
    for expr in [
        "extract(hour from s.seen_at)",
        "date(s.seen_at)",
        "s.seen_at + interval '1 hour'",
    ] {
        let got = codes(
            &time_view(&format!(
                "select s.label, {expr} as x from stock s where s.owner = session.user_id group by s.label limit 10"
            )),
            HOME,
            TOML,
        );
        assert_eq!(got, ["E0214"], "{expr}");
    }
}

#[test]
fn an_interval_is_neither_a_column_nor_a_parameter_nor_a_result() {
    // Type de colonne, de paramètre de vue, d'action, de prédicat : E0208.
    for src in [
        "table slots (id id primary key, length interval not null);".to_string(),
        time_view("select s.id from stock s where s.owner = session.user_id limit 10").replace("n int", "n interval"),
        format!(
            "{STOCK} action a(d interval) as begin delete from stock where owner = session.user_id; end; policy a: authenticated;"
        ),
        "predicate long(d interval) as :d > interval '1 hour';".to_string(),
    ] {
        let e = one_error(&src);
        assert_eq!(e.code, "E0208", "{src}: {e:?}");
        assert!(e.message.contains("unknown type `interval`"), "{e:?}");
        assert!(e.fix.contains(":n * interval '1 minute'"), "{e:?}");
    }
    // Une énumération ne peut pas prendre ce nom.
    assert_eq!(codes("enum interval ('a', 'b');", HOME, TOML), ["E0207"]);
    // Ni stockée, ni rendue par une action.
    for (body, needle) in [
        (
            "update stock set qty = now() - seen_at where owner = session.user_id;",
            "expected `int`, found `interval`",
        ),
        (
            "insert into stock (owner, qty, price, label, bonus) values (session.user_id, 1, 1, 'x', interval '1 hour');",
            "expected `int`, found `interval`",
        ),
        (
            "insert into stock (owner, qty, price, label, bonus) select s.owner, 1, 1, 'x', now() - s.seen_at from stock s where s.owner = session.user_id;",
            "expected `int`, found `interval`",
        ),
        (
            "update stock set seen_at = interval '1 hour' where owner = session.user_id;",
            "expected `timestamp`, found `interval`",
        ),
        (
            "return now() - now() as waited;",
            "an action cannot return an `interval`",
        ),
        (
            "return 2 * interval '1 hour' as waited;",
            "an action cannot return an `interval`",
        ),
    ] {
        let e = one_error(&format!(
            "{STOCK} action a() as begin {body} end; policy a: authenticated;"
        ));
        assert_eq!(e.code, "E0205", "{body}: {e:?}");
        assert!(e.message.contains(needle), "{body}: {}", e.message);
        assert!(e.fix.contains("extract(epoch from"), "{body}: {}", e.fix);
    }
    // Les secondes d'une durée, elles, se stockent et se rendent.
    let res = check(&app(
        &format!(
            "{STOCK}
             action a(pct int, minutes int) as begin
               check :pct between 0 and 100 else 'pct';
               update stock set qty = extract(epoch from now() - seen_at) / 60, price = (price * (100 - :pct) + 50) / 100,
                                seen_at = seen_at + :minutes * interval '1 minute', bought = date(seen_at)
               where owner = session.user_id;
               return extract(epoch from :minutes * interval '1 minute') as seconds, :minutes % 15 as rest, now() + interval '1 day' as until;
             end;
             policy a: authenticated;
             action b(minutes int) as begin
               update stock set seen_at = seen_at + :minutes * interval '1 minute' where owner = session.user_id;
             end;
             policy b: authenticated;
             predicate stale(at timestamp) as now() - :at >= interval '2 hours';
             predicate office_hours(at timestamp) as extract(hour from :at) between 9 and 17 and extract(minute from :at) % 15 = 0;
             view old() as select s.id from stock s where s.owner = session.user_id and stale(s.seen_at) and office_hours(s.seen_at) limit 10;
             policy old: exists (select 1 from stock x where x.owner = session.user_id and x.seen_at > now() - interval '7 days' and extract(dow from x.seen_at) % 7 <> 0);"
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    // `division_by_zero` s'annonce là où l'action divise, et là seulement.
    let codes_of = |n: &str| p.actions[p.action(n).unwrap()].error_codes.clone();
    assert!(codes_of("a").contains(&"division_by_zero".to_string()));
    assert!(codes_of("a").contains(&"overflow".to_string()));
    assert!(!codes_of("b").contains(&"division_by_zero".to_string()));
    assert!(codes_of("b").contains(&"overflow".to_string()));
    assert!(!codes_of("add_note").contains(&"division_by_zero".to_string()));
    // Le texte de la règle rend la source.
    let old = &p.views[p.view("old").unwrap()];
    assert!(
        old.policy_text
            .ends_with("x.seen_at > now() - interval '7 days' and extract(dow from x.seen_at) % 7 <> 0)"),
        "{}",
        old.policy_text
    );
}

#[test]
fn durations_bound_a_timestamp_index_only_when_they_read_no_column_of_the_table() {
    // Les rendez-vous d'un jour : deux bornes sur l'index, aucun filtre.
    let plan = time_plan(
        "select s.id from stock s where s.owner = session.user_id and s.seen_at >= :d + interval '0 seconds' and s.seen_at < :d + interval '1 day' order by s.seen_at, s.id limit 10",
    );
    assert!(
        plan.contains(
            "IndexOnlyRange stock using i/stock/owner+seen_at where owner = session.user_id and seen_at >= :d + interval '0 seconds' and seen_at < :d + interval '1 day'"
        ),
        "{plan}"
    );
    assert!(!plan.contains("Filter"), "{plan}");
    // « En attente depuis deux heures ou plus » : égalités, puis la borne calculée.
    let plan = time_plan(
        "select s.id, s.qty from stock s where s.owner = session.user_id and s.label = 'pending' and s.seen_at <= now() - interval '2 hours' limit 10",
    );
    assert!(
        plan.contains(
            "IndexRange stock using i/stock/owner+label+seen_at where owner = session.user_id and label = 'pending' and seen_at <= now() - interval '2 hours'"
        ),
        "{plan}"
    );
    assert!(!plan.contains("Filter"), "{plan}");
    // « Dans les 24 heures » ; durée calculée d'un paramètre ; `extract` et
    // `date(...)` d'un paramètre ; division.
    for (cond, bound) in [
        (
            "s.seen_at >= now() and s.seen_at < now() + interval '24 hours'",
            "seen_at >= now() and seen_at < now() + interval '1 day'",
        ),
        (
            "s.seen_at between :t - :n * interval '1 minute' and :t + interval '90 seconds'",
            "seen_at >= :t - :n * interval '1 minute' and seen_at <= :t + interval '90 seconds'",
        ),
        (
            "s.seen_at > :d + 1 + interval '0 seconds'",
            "seen_at > :d + 1 + interval '0 seconds'",
        ),
        ("s.bought >= date(:t) - 7", "bought >= date(:t) - 7"),
        (
            "s.bought < date(now() + interval '36 hours')",
            "bought < date(now() + interval '36 hours')",
        ),
        ("s.qty >= extract(hour from :t)", "qty >= extract(hour from :t)"),
        (
            "s.qty = extract(epoch from :t - now()) / 60",
            "qty = extract(epoch from :t - now()) / 60",
        ),
        ("s.qty <= :n / 2 % 10", "qty <= :n / 2 % 10"),
    ] {
        let plan = time_plan(&format!(
            "select s.id, s.price from stock s where s.owner = session.user_id and {cond} limit 10"
        ));
        assert!(
            plan.contains(&format!("where owner = session.user_id and {bound}\n")),
            "{cond}\n{plan}"
        );
        assert!(!plan.contains("Filter"), "{cond}\n{plan}");
    }
    // Lit une colonne de la table : filtre après la lecture, jamais une borne.
    for (cond, filter) in [
        (
            "s.seen_at + s.qty * interval '1 minute' > :t",
            "Filter stock.seen_at + stock.qty * interval '1 minute' > :t",
        ),
        (
            "now() - s.seen_at >= interval '2 hours'",
            "Filter now() - stock.seen_at >= interval '2 hours'",
        ),
        (
            "extract(hour from s.seen_at) >= 9",
            "Filter extract(hour from stock.seen_at) >= 9",
        ),
        ("date(s.seen_at) = :d", "Filter date(stock.seen_at) = :d"),
        (
            "s.seen_at >= s.bought + interval '0 seconds'",
            "Filter stock.seen_at >= stock.bought + interval '0 seconds'",
        ),
        ("s.qty / 2 = :n", "Filter stock.qty / 2 = :n"),
        ("s.qty % 15 = 0", "Filter stock.qty % 15 = 0"),
    ] {
        let plan = time_plan(&format!(
            "select s.id from stock s where s.owner = session.user_id and {cond} limit 10"
        ));
        assert!(plan.contains(filter), "{plan}");
        // La ligne est lue : la colonne du filtre n'est pas dans l'index.
        assert!(
            plan.contains("IndexRange stock using i/stock/owner where owner = session.user_id\n"),
            "{plan}"
        );
    }
    // Une durée seule ne borne pas une table, pas plus qu'un littéral : parcours complet.
    for cond in [
        "s.seen_at <= now() - interval '2 hours'",
        "s.label = 'pending' and s.seen_at <= now() - interval '2 hours'",
        "extract(hour from s.seen_at) = :n",
        "s.qty = extract(hour from now())",
    ] {
        assert_eq!(
            codes(
                &time_view(&format!("select s.id from stock s where {cond} limit 10")),
                HOME,
                TOML
            ),
            ["E0401"],
            "{cond}"
        );
    }
}

/// Un lien symbolique ou un fichier spécial de `static/` n'est jamais lu :
/// il servirait un fichier hors de l'application, ou bloquerait la lecture.
#[cfg(unix)]
#[test]
fn static_links_and_special_files_are_refused() {
    let dir = std::env::temp_dir().join(format!("lingot-static-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("static")).unwrap();
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("secret.txt"), "secret").unwrap();
    std::fs::write(dir.join("static/ok.txt"), "ok").unwrap();
    std::os::unix::fs::symlink(dir.join("secret.txt"), dir.join("static/leak.txt")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", dir.join("static/zero.txt")).unwrap();
    let set = lingot_check::SourceSet::load(&dir).unwrap();
    let names: Vec<&str> = set.statics.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, ["leak.txt@", "ok.txt", "zero.txt@"]);
    assert!(set.statics.iter().all(|s| s.0 == "ok.txt" || s.1.is_empty()));
    let res = check(&set);
    let refused: Vec<&str> = res
        .errors
        .iter()
        .filter(|e| e.code == "E0108")
        .map(|e| e.message.as_str())
        .collect();
    assert_eq!(refused.len(), 2, "{:#?}", res.errors);
    assert!(refused.iter().all(|m| m.contains("symbolic link")), "{refused:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Troisième tranche : texte, lecture d'une valeur dans une action ----

const SHOP: &str = "enum state ('open', 'closed');
table coupons (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  code text not null,
  label text,
  cents int not null,
  max_uses int not null,
  uses int not null default 0,
  state state not null default 'open',
  day date,
  at timestamp not null default now(),
  active bool not null default true,
  unique (code)
);
table files (
  id id primary key,
  coupon_id id not null references coupons(id) on delete cascade,
  name text not null,
  unique (coupon_id, name)
);";

fn text_view(body: &str) -> String {
    format!("{SHOP} view v(code text, n int) as {body}; policy v: authenticated;")
}

fn text_plan(body: &str) -> String {
    let res = check(&app(&text_view(body), HOME, TOML));
    assert!(res.errors.is_empty(), "{body}\n{:#?}", res.errors);
    lingot_check::report::explain(&res.program.unwrap(), "v")
        .unwrap()
        .plan
        .join("\n")
}

fn shop_action(body: &str) -> String {
    format!("{SHOP} action a(coupon_id id, code text, n int) as begin {body} end; policy a: authenticated;")
}

#[test]
fn concatenation_and_text_function_types() {
    use lingot_check::ir::{ColType, Ty};
    // Admis : un texte avec un texte, un `int`, une `date`, un `timestamp`, une énumération.
    let res = check(&app(
        &text_view(
            "select c.id, c.code || '-' || c.cents as a, c.cents || ' cents' as b, c.day || '' as d, 'le ' || c.at as t,
                    c.state || '!' as s, c.label || c.code as maybe, upper(c.code) as up, trim(c.label) as tr,
                    lpad(c.cents % 100, 2, '0') as pad, lpad(c.code, 10, ' ') as padded, lpad(c.label, 100, 'é') as wide,
                    (c.cents / 100) || ',' || lpad(c.cents % 100, 2, '0') || ' €' as amount,
                    length(c.code || c.code) as len, coalesce(c.label, '') || :n as with_param
             from coupons c where c.owner = session.user_id and c.code || 'x' <> :code and upper(c.code) = 'A' limit 10",
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let out = &p.views[p.view("v").unwrap()].out;
    for f in &out[1..13] {
        assert_eq!(f.ty, Ty::Scalar(ColType::Text), "{}", f.name);
    }
    assert_eq!(out[13].ty, Ty::Scalar(ColType::Int));
    // Refusés, chacun avec sa correction.
    for (expr, message, fix) in [
        ("c.active || 'x'", "`bool` does not convert to `text`", "{{#if}}"),
        ("'x' || c.active", "`bool` does not convert to `text`", "{{#if}}"),
        ("c.id || 'x'", "`id` does not convert to `text`", "names a row"),
        (
            "'x' || session.user_id",
            "`id` does not convert to `text`",
            "names a row",
        ),
        (
            "'x' || (now() - c.at)",
            "`interval` does not convert to `text`",
            "extract(epoch from",
        ),
        // Au moins un des deux opérandes est un texte.
        (
            "c.cents || c.uses",
            "cannot apply `||` to `int` and `int`: one side must be a `text`",
            "'' || a || b",
        ),
        (
            "c.cents || c.day",
            "cannot apply `||` to `int` and `date`",
            "'' || a || b",
        ),
        (
            "c.cents || c.uses || 'x'",
            "cannot apply `||` to `int` and `int`",
            "'' || a || b",
        ),
        (
            "c.state || c.day",
            "cannot apply `||` to `state` and `date`",
            "'' || a || b",
        ),
        // Un `null` écrit en toutes lettres.
        (
            "c.code || null",
            "`||` with a literal `null` is always null",
            "coalesce(value, '')",
        ),
        (
            "null || c.code",
            "`||` with a literal `null` is always null",
            "coalesce(value, '')",
        ),
        // Le résultat est un texte, et rien d'autre.
        (
            "(c.code || 'x') + 1",
            "cannot apply `+` to `text` and `int`",
            "`int` values",
        ),
        // Fonctions : un seul argument, de type texte.
        (
            "upper(c.cents)",
            "argument of `upper`: expected `text`, found `int`",
            "`text`",
        ),
        (
            "trim(c.day)",
            "argument of `trim`: expected `text`, found `date`",
            "`text`",
        ),
        // `lpad` : un texte ou un `int`, une largeur littérale de 1 à 100, un caractère littéral.
        (
            "lpad(c.day, 2, '0')",
            "first argument of `lpad`: expected `text` or `int`, found `date`",
            "lpad(value, n, 'c')",
        ),
        ("lpad(c.active, 2, '0')", "found `bool`", "lpad(value, n, 'c')"),
        ("lpad(null, 2, '0')", "first argument of `lpad`", "`text`"),
        ("lpad(c.code, 0, '0')", "between 1 and 100", "lpad(value, n, 'c')"),
        ("lpad(c.code, 101, '0')", "between 1 and 100", "lpad(value, n, 'c')"),
        ("lpad(c.code, -2, '0')", "between 1 and 100", "lpad(value, n, 'c')"),
        (
            "lpad(c.code, :n, '0')",
            "between 1 and 100",
            "a parameter or a computed width",
        ),
        ("lpad(c.code, 1 + 1, '0')", "between 1 and 100", "computed width"),
        (
            "lpad(c.code, 2, '00')",
            "exactly one character",
            "one character in quotes",
        ),
        (
            "lpad(c.code, 2, '')",
            "exactly one character",
            "one character in quotes",
        ),
        ("lpad(c.code, 2, 0)", "exactly one character", "one character in quotes"),
        (
            "lpad(c.code, 2, c.code)",
            "exactly one character",
            "one character in quotes",
        ),
    ] {
        let e = one_error(&text_view(&format!(
            "select c.id, {expr} as x from coupons c where c.owner = session.user_id limit 10"
        )));
        assert_eq!(e.code, "E0205", "{expr} -> {e:?}");
        assert!(e.message.contains(message), "{expr} -> {e:?}");
        assert!(e.fix.contains(fix), "{expr} -> {e:?}");
    }
    // Mauvais nombre d'arguments : la signature est dans la correction.
    for (expr, sig) in [
        ("upper()", "upper(text)"),
        ("trim(c.code, 'x')", "trim(text)"),
        ("lpad(c.code, 2)", "lpad(value, n, 'c')"),
        ("lpad(c.code)", "lpad(value, n, 'c')"),
    ] {
        let e = one_error(&text_view(&format!(
            "select c.id, {expr} as x from coupons c where c.owner = session.user_id limit 10"
        )));
        assert_eq!(
            (e.code, e.fix.as_str()),
            ("E0204", format!("write `{sig}`").as_str()),
            "{expr}"
        );
    }
    // Une fonction inconnue cite les nouvelles.
    let e = one_error(&text_view(
        "select c.id, rpad(c.code, 2, '0') as x from coupons c where c.owner = session.user_id limit 10",
    ));
    assert!(
        e.code == "E0204" && e.fix.contains("`upper(text)`, `trim(text)`, `lpad(value, n, 'c')`"),
        "{e:?}"
    );
    // Un texte calculé ne va pas dans une colonne d'un autre type, ni un nul dans une colonne `not null`.
    let e = one_error(&shop_action(
        "update coupons set cents = 'x' || :n where id = :coupon_id and owner = session.user_id;",
    ));
    assert!(
        e.code == "E0205" && e.message.contains("expected `int`, found `text`"),
        "{e:?}"
    );
    let e = one_error(&format!(
        "{SHOP} action a(label text = null) as begin
           update coupons set code = 'c-' || :label where owner = session.user_id;
         end; policy a: authenticated;"
    ));
    assert!(e.code == "E0205" && e.message.contains("may be null"), "{e:?}");
    // Les noms des fonctions sont pris : pas de prédicat homonyme.
    for name in ["upper", "trim", "lpad"] {
        let got = codes(&format!("predicate {name}(a id) as :a = session.user_id;"), HOME, TOML);
        assert_eq!(got, ["E0207"], "{name}");
    }
}

#[test]
fn a_text_expression_bounds_an_index_only_when_it_reads_no_column_of_the_table() {
    // Constante de la requête : elle borne l'index unique, comme un paramètre.
    let plan = text_plan("select c.id from coupons c where c.code = upper(trim(:code)) limit 1");
    assert!(
        plan.contains("IndexOnlyRange coupons using u/coupons/code where code = upper(trim(:code)) (at most one row)")
            || plan
                .contains("IndexRange coupons using u/coupons/code where code = upper(trim(:code)) (at most one row)"),
        "{plan}"
    );
    assert!(!plan.contains("Filter"), "{plan}");
    // Une concaténation et `lpad` aussi ; la conversion d'un calcul garde ses parenthèses.
    let plan = text_plan(
        "select c.id from coupons c where c.code = 'c-' || lpad(:n, 4, '0') || '-' || (:n + 1) and c.owner = session.user_id limit 1",
    );
    assert!(
        plan.contains("where code = 'c-' || lpad(:n, 4, '0') || '-' || (:n + 1) (at most one row)"),
        "{plan}"
    );
    // Lit une colonne de la table : filtre après la lecture, jamais une borne.
    for (cond, filter) in [
        ("upper(c.code) = :code", "Filter upper(coupons.code) = :code"),
        (
            "c.code = c.label || :code",
            "Filter coupons.code = coupons.label || :code",
        ),
        ("trim(c.code) = 'A'", "Filter trim(coupons.code) = 'A'"),
    ] {
        let plan = text_plan(&format!(
            "select c.id from coupons c where c.owner = session.user_id and {cond} limit 10"
        ));
        assert!(plan.contains(filter), "{plan}");
        assert!(plan.contains("where owner = session.user_id\n"), "{plan}");
        // Seule, elle ne borne rien : parcours complet.
        assert_eq!(
            codes(
                &text_view(&format!("select c.id from coupons c where {cond} limit 10")),
                HOME,
                TOML
            ),
            ["E0401"],
            "{cond}"
        );
    }
    // Un texte sans paramètre ni colonne est un littéral : il ne borne pas seul.
    assert_eq!(
        codes(
            &text_view("select c.id from coupons c where c.label = upper('a') || 'b' limit 10"),
            HOME,
            TOML
        ),
        ["E0401"]
    );
}

#[test]
fn text_in_actions_policies_and_groups() {
    let res = check(&app(
        &format!(
            "{SHOP}
             action make(code text, cents int) as begin
               check length(trim(:code)) between 1 and 20 else 'code_length';
               let id = insert into coupons (owner, code, label, cents, max_uses)
                        values (session.user_id, upper(trim(:code)), 'Bon ' || (:cents / 100) || ',' || lpad(:cents % 100, 2, '0') || ' €', :cents, 1) returning id;
               update coupons set label = label || ' (' || state || ')' where id = :id;
               return upper(trim(:code)) as code, :cents || '' as shown;
             end;
             policy make: authenticated;
             action plain(code text) as begin
               insert into coupons (owner, code, cents, max_uses) values (session.user_id, :code, 1, 1);
             end;
             policy plain: authenticated;
             predicate mine(code text) as exists (select 1 from coupons x where x.code = upper(trim(:code)) and x.owner = session.user_id);
             view by_state() as select c.state, c.state || ': ' || count(*) as line from coupons c where c.owner = session.user_id group by c.state order by c.state limit 10;
             policy by_state: authenticated;
             view one(code text) returns one as select c.id, upper(c.code) as code from coupons c where c.code = upper(trim(:code));
             policy one: mine(:code || '');"
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    // Un texte calculé peut dépasser la taille admise : le code `overflow` s'annonce.
    let codes_of = |n: &str| p.actions[p.action(n).unwrap()].error_codes.clone();
    assert!(codes_of("make").contains(&"overflow".to_string()));
    assert!(!codes_of("plain").contains(&"overflow".to_string()));
    use lingot_check::ir::ColType;
    assert_eq!(
        p.actions[p.action("make").unwrap()].returns,
        [
            ("code".to_string(), ColType::Text),
            ("shown".to_string(), ColType::Text)
        ]
    );
    // Le texte de la règle se relit tel qu'il est écrit.
    assert_eq!(p.views[p.view("one").unwrap()].policy_text, "mine(:code || '')");
    // Une colonne hors du groupe reste refusée dans une concaténation.
    let got = codes(
        &format!(
            "{SHOP} view g() as select c.state, c.code || 'x' as q from coupons c where c.owner = session.user_id group by c.state limit 10; policy g: authenticated;"
        ),
        HOME,
        TOML,
    );
    assert_eq!(got, ["E0214"]);
    // Un paramètre transformé ne désigne pas la ligne que la règle a contrôlée.
    let guarded = |cond: &str| {
        codes(
            &format!(
                "{SHOP} action del(code text) as begin delete from coupons where {cond}; end;
                 policy del: exists (select 1 from coupons x where x.owner = session.user_id and x.code = :code);"
            ),
            HOME,
            TOML,
        )
    };
    // Depuis le contrôle des écritures du 6 décembre 2026, `code = :code`
    // n'est plus admis non plus : un texte n'a pas de domaine (rapport n° 6,
    // cas c).
    assert_eq!(guarded("code = :code"), ["E0305"]);
    assert_eq!(guarded("code = upper(:code)"), ["E0305"]);
    assert_eq!(guarded("code = trim(:code)"), ["E0305"]);
    assert_eq!(guarded("code = :code || ''"), ["E0305"]);
    assert_eq!(guarded("code = lpad(:code, 3, '0')"), ["E0305"]);
}

#[test]
fn let_select_reads_one_value() {
    use lingot_check::ir::{CStmt, ColType};
    let res = check(&app(
        &shop_action(
            "let k = select count(*) from files f where f.coupon_id = :coupon_id;
             let named = select count(f.name) filter (where f.name <> 'x') from files f where f.coupon_id = :coupon_id;
             let total = select sum(c.cents) from coupons c where c.owner = session.user_id;
             let safe = select coalesce(sum(c.cents), 0) from coupons c where c.owner = session.user_id;
             let last = select max(c.at) from coupons c where c.owner = session.user_id;
             let price = select c.cents from coupons c where c.id = :coupon_id;
             let by_code = select c.max_uses - c.uses from coupons c where c.code = upper(trim(:code));
             let label = select c.label || ' (' || c.state || ')' from coupons c where c.id = :coupon_id;
             let state = select c.state from files f join coupons c on c.id = f.coupon_id where f.coupon_id = :coupon_id and f.name = :code;
             check :k < 3 else 'too_many';
             check :by_code > 0 and :price is not null else 'used_up';
             insert into files (coupon_id, name) values (:coupon_id, :code || '-' || :k);
             update coupons set cents = coalesce(:price, 0) * (100 - :n) / 100, uses = :k + :safe where id = :coupon_id and owner = session.user_id;
             return :k as n, :named as named, :total as total, :safe as safe, :last as last, :price as price, :label as label, :state as state;",
        ),
        HOME,
        TOML,
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let a = &p.actions[p.action("a").unwrap()];
    assert_eq!(a.nlets, 9);
    let state = ColType::Enum(p.schema.enums.iter().position(|e| e.0 == "state").unwrap() as u16);
    assert_eq!(
        a.returns.iter().map(|r| r.1).collect::<Vec<_>>(),
        [
            ColType::Int,
            ColType::Int,
            ColType::Int,
            ColType::Int,
            ColType::Timestamp,
            ColType::Int,
            ColType::Text,
            state
        ]
    );
    assert_eq!(
        a.stmts.iter().filter(|s| matches!(s, CStmt::LetSelect { .. })).count(),
        9
    );
    // `lingot access` compte les tables lues.
    let access = lingot_check::report::access(&p);
    let entry = access.iter().find(|e| e.name == "a").unwrap();
    assert_eq!(entry.reads, ["coupons", "files"]);
    assert_eq!(entry.writes, ["coupons", "files"]);

    // Nullabilité : `count` et `coalesce(<agrégat>, <valeur>)` ne sont jamais nuls ; le reste peut l'être.
    let into_not_null = |read: &str| {
        codes(
            &shop_action(&format!(
                "let v = {read}; update coupons set cents = :v where id = :coupon_id and owner = session.user_id;"
            )),
            HOME,
            TOML,
        )
    };
    assert!(into_not_null("select count(*) from files f where f.coupon_id = :coupon_id").is_empty());
    assert!(
        into_not_null("select coalesce(sum(c.cents), 0) from coupons c where c.owner = session.user_id").is_empty()
    );
    for read in [
        "select sum(c.cents) from coupons c where c.owner = session.user_id",
        "select max(c.cents) from coupons c where c.owner = session.user_id",
        // Une colonne `not null` lue dans une ligne qui peut manquer.
        "select c.cents from coupons c where c.id = :coupon_id",
        "select coalesce(c.cents, 0) from coupons c where c.id = :coupon_id",
    ] {
        assert_eq!(into_not_null(read), ["E0205"], "{read}");
    }
    // Le type est celui de l'expression.
    let e = one_error(&shop_action(
        "let v = select c.code from coupons c where c.id = :coupon_id; check :v > 3 else 'x';",
    ));
    assert!(
        e.code == "E0205" && e.message.contains("cannot compare `text` with `int`"),
        "{e:?}"
    );
}

#[test]
fn let_select_refuses_lists_scans_and_unnamed_rows() {
    for (body, code, message, fix) in [
        // Plusieurs lignes possibles : le `fix` propose l'agrégat ou l'égalité sur `id`.
        (
            "let v = select c.cents from coupons c where c.owner = session.user_id;",
            "E0216",
            "`let v` may read several rows of `coupons`",
            "`c.id = <value>`",
        ),
        (
            "let v = select c.cents from coupons c where c.owner = session.user_id;",
            "E0216",
            "several rows",
            "select count(*)",
        ),
        // Une contrainte `unique` incomplète ne désigne pas une ligne.
        (
            "let v = select f.name from files f where f.coupon_id = :coupon_id;",
            "E0216",
            "may read several rows of `files`",
            "every column of a `unique` constraint",
        ),
        // Une table jointe à plusieurs lignes non plus.
        (
            "let v = select f.name from coupons c join files f on f.coupon_id = c.id where c.id = :coupon_id;",
            "E0216",
            "may read several rows",
            "joined tables too",
        ),
        // Parcours complet : même règle que pour une vue.
        (
            "let v = select count(*) from coupons c;",
            "E0401",
            "full scan of table `coupons`",
            "equality",
        ),
        (
            "let v = select count(*) from coupons c where c.cents > :n;",
            "E0401",
            "full scan",
            "inequality",
        ),
        (
            "let v = select c.cents from coupons c where c.state = 'open';",
            "E0401",
            "full scan",
            "equality",
        ),
        // Une valeur, sans nom.
        (
            "let v = select c.cents, c.uses from coupons c where c.id = :coupon_id;",
            "E0216",
            "selects several values",
            "one `let` per value",
        ),
        (
            "let v = select c.cents as cents from coupons c where c.id = :coupon_id;",
            "E0216",
            "names its value with `as`",
            "without `as`",
        ),
        // Ni tri, ni limite, ni groupe.
        (
            "let v = select c.cents from coupons c where c.owner = session.user_id order by c.cents limit 1;",
            "E0216",
            "cannot use `order by`",
            "`min(...)` or `max(...)`",
        ),
        (
            "let v = select c.cents from coupons c where c.id = :coupon_id limit 1;",
            "E0216",
            "cannot use `limit`",
            "remove `limit`",
        ),
        (
            "let v = select count(*) from coupons c where c.owner = session.user_id group by c.state;",
            "E0216",
            "cannot use `group by`",
            "remove `group by`",
        ),
        // Un agrégat seul, ou sous `coalesce`.
        (
            "let v = select count(*) + 1 from coupons c where c.owner = session.user_id;",
            "E0214",
            "mixes an aggregate",
            ":n + 1",
        ),
        (
            "let v = select c.cents + count(*) from coupons c where c.id = :coupon_id;",
            "E0214",
            "mixes an aggregate",
            "aggregate alone",
        ),
        // Les sous-requêtes de projection restent celles des vues.
        (
            "let v = select (select count(*) from files f where f.coupon_id = c.id) from coupons c where c.id = :coupon_id;",
            "E0404",
            "only allowed in the select list of a view",
            "remove",
        ),
        // Ni durée, ni `null` nu.
        (
            "let v = select now() - c.at from coupons c where c.id = :coupon_id;",
            "E0205",
            "cannot return an `interval`",
            "extract(epoch from",
        ),
        (
            "let v = select null from coupons c where c.id = :coupon_id;",
            "E0205",
            "has no type",
            "column",
        ),
        // Le nom est neuf.
        (
            "let n = select count(*) from files f where f.coupon_id = :coupon_id;",
            "E0207",
            "`n` is already a parameter or a variable",
            "another name",
        ),
        (
            "let v = select count(*) from files f where f.coupon_id = :coupon_id; let v = select count(*) from files f where f.coupon_id = :coupon_id;",
            "E0207",
            "`v` is already",
            "another name",
        ),
        // Lu avant d'être défini.
        (
            "check :v < 3 else 'x'; let v = select count(*) from files f where f.coupon_id = :coupon_id;",
            "E0203",
            "unknown parameter `:v`",
            "declare",
        ),
    ] {
        let e = one_error(&shop_action(body));
        assert_eq!(e.code, code, "{body} -> {e:?}");
        assert!(e.message.contains(message), "{body} -> {e:?}");
        assert!(e.fix.contains(fix), "{body} -> {e:?}");
    }
    // Un `let` fautif ne fait pas signaler ses usages une seconde fois.
    let e = one_error(&shop_action(
        "let v = select c.cents from coupons c where c.owner = session.user_id; check :v < 3 else 'x';",
    ));
    assert_eq!(e.code, "E0216");
    // Un agrégat dans une condition reste refusé : le `fix` dit de le lire d'abord.
    for body in [
        "check count(*) < 3 else 'x';",
        "check exists (select count(*) from files f where f.coupon_id = :coupon_id) else 'x';",
    ] {
        let e = one_error(&shop_action(body));
        assert!(
            e.code == "E0214" && e.fix.contains("let n = select count(*)"),
            "{body} -> {e:?}"
        );
    }
}

/// Les règles d'accès des écritures ne s'affaiblissent pas : une valeur lue
/// par `let ... = select` ne désigne jamais la ligne d'un `update` ou d'un
/// `delete`, alors qu'une ligne créée par `let ... = insert ... returning` le
/// fait, comme avant.
#[test]
fn a_value_read_by_let_select_does_not_designate_a_row() {
    let action = |body: &str| codes(&shop_action(body), HOME, TOML);
    // Lue, même dans une ligne de l'utilisateur : refusé.
    for body in [
        "let v = select c.id from coupons c where c.code = :code; delete from coupons where id = :v;",
        "let v = select c.id from coupons c where c.id = :coupon_id and c.owner = session.user_id; update coupons set uses = 1 where id = :v;",
        "let v = select max(f.coupon_id) from files f where f.coupon_id = :coupon_id; delete from files where coupon_id = :v;",
        "let v = select count(*) from files f where f.coupon_id = :coupon_id; update coupons set uses = :v where id = :coupon_id;",
    ] {
        assert_eq!(action(body), ["E0305"], "{body}");
    }
    // Avec la session dans le `where`, la valeur lue sert librement.
    assert!(
        action(
            "let v = select c.id from coupons c where c.code = :code;
             let k = select count(*) from files f where f.coupon_id = :coupon_id;
             update coupons set uses = :k where id = :v and owner = session.user_id;"
        )
        .is_empty()
    );
    // Une ligne créée par l'action reste désignée par son `let`.
    assert!(
        action(
            "let id = insert into coupons (owner, code, cents, max_uses) values (session.user_id, :code, 1, 1) returning id;
             let k = select count(*) from files f where f.coupon_id = :coupon_id;
             update coupons set uses = :k where id = :id;"
        )
        .is_empty()
    );
    // Une action publique suit la même règle : la ligne trouvée par un code
    // secret s'écrit sous la dérogation `unscoped`.
    let got = codes(
        &format!(
            "{SHOP} action a(code text) as begin
               let v = select c.id from coupons c where c.code = :code;
               update coupons set uses = uses + 1 where id = :v;
             end; policy a: public unscoped (coupons);"
        ),
        HOME,
        TOML,
    );
    assert!(got.is_empty(), "{got:?}");
}

/// E0305, rapport n° 5 du testeur : une écriture n'est couverte que par une
/// égalité réelle entre une colonne et une valeur contrôlée. Mentionner la
/// session, blanchir un paramètre par une insertion ou citer le paramètre
/// dans la règle sans le comparer ne suffit pas.
#[test]
fn a_write_is_covered_only_by_a_real_equality() {
    let action = |body: &str| codes(&shop_action(body), HOME, TOML);
    for body in [
        // La session citée sans rien restreindre.
        "update coupons set uses = 1 where id = :coupon_id and session.user_id is not null;",
        "update coupons set uses = 1 where id = :coupon_id and (owner = session.user_id or 1 = 1);",
        "delete from coupons where id = :coupon_id and owner <> session.user_id;",
        "delete from coupons where id = :coupon_id and not (owner = session.user_id);",
        "delete from coupons where id = :coupon_id and coalesce(owner, session.user_id) = owner;",
        // Un paramètre recopié par `returning` d'une autre colonne que `id`.
        "let t = insert into files (coupon_id, name) values (:coupon_id, 'x') returning coupon_id;
         delete from coupons where id = :t;",
    ] {
        assert_eq!(action(body), ["E0305"], "{body}");
    }
    // Admis : égalité avec la session, directe ou dans un `exists`.
    for body in [
        "update coupons set uses = 1 where id = :coupon_id and owner = session.user_id;",
        "delete from files where coupon_id = :coupon_id and exists (select 1 from coupons c where c.id = files.coupon_id and c.owner = session.user_id);",
    ] {
        assert!(action(body).is_empty(), "{body}: {:?}", action(body));
    }
    // Une règle qui cite le paramètre sans le comparer à une colonne ne le contrôle pas.
    let with_policy = |policy: &str| {
        codes(
            &format!(
                "{SHOP} action a(coupon_id id) as begin delete from coupons where id = :coupon_id; end; policy a: {policy};"
            ),
            HOME,
            TOML,
        )
    };
    assert_eq!(
        with_policy(":coupon_id is not null and session.user_id is not null"),
        ["E0305"]
    );
    assert_eq!(
        with_policy(":coupon_id = :coupon_id and session.user_id is not null"),
        ["E0305"]
    );
    let owner = "exists (select 1 from coupons c where c.id = :coupon_id and c.owner = session.user_id)";
    assert!(with_policy(owner).is_empty());
    // Une branche de rôle ne contrôle pas le paramètre (rapport n° 7) : refusé sans dérogation.
    assert_eq!(
        with_policy(&format!(
            "{owner} or exists (select 1 from coupons k where k.owner = session.user_id and k.code = 'admin')"
        )),
        ["E0305"]
    );
}

/// `migrate` : chaque forme se vérifie contre les tables de la source, sans
/// la base.
#[test]
fn migrate_declarations_are_checked_against_the_source() {
    for ok in [
        "migrate drop table drafts;",
        "migrate drop column notes.body;",
        "migrate rename table memos to notes;",
        "migrate rename column notes.name to title;",
        "migrate drop table drafts; migrate drop column notes.body; migrate rename column notes.name to title;",
    ] {
        assert_eq!(codes(ok, HOME, TOML), Vec::<&str>::new(), "{ok}");
    }
    let res = check(&app(
        "migrate rename table memos to notes; migrate drop column notes.body;",
        HOME,
        TOML,
    ));
    let program = res.program.unwrap();
    assert_eq!(
        program.migrations.iter().map(|m| m.to_string()).collect::<Vec<_>>(),
        [
            "migrate rename table memos to notes;",
            "migrate drop column notes.body;"
        ]
    );
    for bad in [
        // Supprimer ce qui est encore déclaré.
        "migrate drop table notes;",
        "migrate drop column notes.title;",
        "migrate drop column drafts.title;",
        // Renommer vers un nom absent, ou depuis un nom encore présent.
        "migrate rename table notes to memos;",
        "table memos (id id primary key); migrate rename table memos to notes;",
        "migrate rename column notes.title to name;",
        "migrate rename column notes.pinned to title;",
        "migrate rename column drafts.a to b;",
        // La table intégrée.
        "migrate drop table auth_user;",
        "migrate drop column auth_user.phone;",
        "migrate rename table auth_user to notes;",
        "migrate rename table members to auth_user;",
        "migrate rename column auth_user.mail to email;",
        // Doublons et contradictions.
        "migrate drop table drafts; migrate drop table drafts;",
        "migrate drop table memos; migrate rename table memos to notes;",
        "migrate rename table memos to notes; migrate rename table drafts to notes;",
        "migrate drop column notes.body; migrate rename column notes.body to title;",
        "migrate rename column notes.a to title; migrate rename column notes.b to title;",
    ] {
        assert_eq!(codes(bad, HOME, TOML), ["E0701"], "{bad}");
    }
}

/// Un gabarit commun en erreur ne fait pas dire en plus, pour chaque page,
/// qu'il ne place pas le contenu : une seule erreur, celle du gabarit.
#[test]
fn a_broken_layout_is_reported_once() {
    let mut src = app(
        "page \"/a\" () render \"login.html\" layout \"base.html\";\npage \"/b\" () render \"login.html\" layout \"base.html\";",
        HOME,
        TOML,
    );
    src.templates.push((
        "base.html".into(),
        "<main><div lingot-live=\"x\">a</div>{{> content}}</main>".into(),
    ));
    let res = check(&src);
    let codes: Vec<_> = res.errors.iter().map(|e| e.code).collect();
    assert_eq!(codes, ["E0512"], "{:#?}", res.errors);
}

/// E0512 à travers une inclusion (contre-essai du rapport n° 24, C.2) : un
/// gabarit qui porte une zone `lingot-live` n'entre ni dans un bloc ni dans
/// une autre zone par `{{> nom}}`. Inclus à la racine, il reste admis.
#[test]
fn a_live_zone_does_not_enter_a_block_or_a_zone_through_an_include() {
    let with = |home: &str, more: &[(&str, &str)], extra: &str| {
        let mut src = app(extra, home, TOML);
        for (name, html) in more {
            src.templates.push((name.to_string(), html.to_string()));
        }
        let res = check(&src);
        for e in &res.errors {
            assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
        }
        assert_eq!(res.program.is_none(), !res.errors.is_empty());
        res.errors
    };
    let part: &[(&str, &str)] = &[("_part.html", "<p lingot-live>x</p>")];
    let rest = "<form lingot-action=\"add_note\"><input name=\"title\"></form>";

    // Les trois formes du rapport : dans un `{{#each}}`, un `{{#if}}`, une zone.
    for (home, inside) in [
        (
            "{{#each notes.rows as n}}{{> part}}{{/each}}",
            "`{{#if}}` or `{{#each}}`",
        ),
        ("{{#if notes.rows}}{{> part}}{{/if}}", "`{{#if}}` or `{{#each}}`"),
        (
            "{{#if notes.rows}}a{{else}}{{> part}}{{/if}}",
            "`{{#if}}` or `{{#each}}`",
        ),
        (
            "{{#each notes.rows as n}}a{{else}}{{> part}}{{/each}}",
            "`{{#if}}` or `{{#each}}`",
        ),
        ("<div lingot-live>{{> part}}</div>", "another live zone"),
    ] {
        let errors = with(&format!("{home}{rest}"), part, "");
        let codes: Vec<_> = errors.iter().map(|e| e.code).collect();
        assert_eq!(codes, ["E0512"], "{home}: {errors:#?}");
        // Dit à l'endroit de l'inclusion, en nommant le gabarit inclus.
        let e = &errors[0];
        assert!(e.file.ends_with("home.html"), "{e:?}");
        assert_eq!(e.line, 1, "{e:?}");
        assert!(
            e.message.contains("`_part.html`") && e.message.contains(inside),
            "{e:?}"
        );
        assert!(e.fix.contains("`_part.html`"), "{e:?}");
    }

    // À la racine, hors bloc et hors zone : admis, même deux fois, même
    // après une zone fermée, même par un gabarit intermédiaire.
    for home in [
        "{{> part}}",
        "{{> part}}{{> part}}",
        "<div lingot-live>a</div>{{> part}}{{#each notes.rows as n}}{{n.title}}{{/each}}",
        "{{> outer}}",
    ] {
        let more = [part[0], ("_outer.html", "<section>{{> part}}</section>")];
        let errors = with(&format!("{home}{rest}"), &more, "");
        assert!(errors.is_empty(), "{home}: {errors:#?}");
    }
    // Un gabarit sans zone s'inclut partout.
    let plain: &[(&str, &str)] = &[("_part.html", "<p>x</p>")];
    let home = "{{#each notes.rows as n}}{{> part}}{{/each}}<div lingot-live>{{> part}}</div>";
    let errors = with(&format!("{home}{rest}"), plain, "");
    assert!(errors.is_empty(), "{errors:#?}");

    // La zone est plus loin : le bloc est dans la page, la zone deux
    // inclusions plus bas ; ou le bloc est dans un gabarit inclus à la racine.
    let far = [part[0], ("_outer.html", "<section>{{> part}}</section>")];
    let errors = with(
        &format!("{{{{#if notes.rows}}}}{{{{> outer}}}}{{{{/if}}}}{rest}"),
        &far,
        "",
    );
    assert_eq!(
        errors.iter().map(|e| e.code).collect::<Vec<_>>(),
        ["E0512"],
        "{errors:#?}"
    );
    assert!(errors[0].file.ends_with("home.html") && errors[0].message.contains("`_part.html`"));
    let deep = [part[0], ("_outer.html", "{{#if session.user_id}}{{> part}}{{/if}}")];
    let errors = with(&format!("{{{{> outer}}}}{rest}"), &deep, "");
    assert_eq!(
        errors.iter().map(|e| e.code).collect::<Vec<_>>(),
        ["E0512"],
        "{errors:#?}"
    );
    assert!(errors[0].file.ends_with("_outer.html"), "{:?}", errors[0]);

    // Le gabarit commun est une inclusion comme une autre : `{{> content}}`
    // dans un bloc ou dans une zone, avec une page qui porte une zone.
    let zoned = format!("<p lingot-live>x</p>{rest}");
    for (layout, fine) in [
        ("<main>{{> content}}</main>", true),
        ("<main lingot-live>{{> content}}</main>", false),
        ("<main>{{#if session.user_id}}{{> content}}{{/if}}</main>", false),
    ] {
        let page = "page \"/zoned\" () load notes = my_notes() render \"home.html\" layout \"base.html\";";
        let errors = with(&zoned, &[("base.html", layout)], page);
        let codes: Vec<_> = errors.iter().map(|e| e.code).collect();
        if fine {
            assert!(errors.is_empty(), "{layout}: {errors:#?}");
        } else {
            assert_eq!(codes, ["E0512"], "{layout}: {errors:#?}");
            assert!(errors[0].file.ends_with("base.html"), "{:?}", errors[0]);
            assert!(errors[0].message.contains("`home.html`"), "{:?}", errors[0]);
        }
    }

    // Un gabarit partagé par deux pages ne le dit qu'une fois.
    let two = "page \"/again\" () load notes = my_notes() render \"home.html\";";
    let errors = with(
        &format!("{{{{#if notes.rows}}}}{{{{> part}}}}{{{{/if}}}}{rest}"),
        part,
        two,
    );
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

#[test]
fn backup_dir_is_checked_and_defaults_beside_the_data_file() {
    let res = check(&app("", HOME, TOML));
    assert_eq!(res.program.unwrap().config.backup_dir, "data/backups");
    let with = |v: &str| format!("{TOML}backup_dir = {v}\n");
    let res = check(&app("", HOME, &with("\"/var/backups/notes\"")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert_eq!(res.program.unwrap().config.backup_dir, "/var/backups/notes");
    for bad in ["\"\"", "backups", "1"] {
        let res = check(&app("", HOME, &with(bad)));
        assert_eq!(res.errors.len(), 1, "{bad}: {:#?}", res.errors);
        assert_eq!(res.errors[0].code, "E0130");
        assert!(
            res.errors[0].fix.contains("backup_dir = \"data/backups\""),
            "{:?}",
            res.errors
        );
    }
    // Sans dossier dans `path`, les sauvegardes vont dans `backups`.
    let flat = TOML.replace("data/notes.redb", "notes.redb");
    assert_eq!(
        check(&app("", HOME, &flat)).program.unwrap().config.backup_dir,
        "backups"
    );
}

/// Issue #10 : un `load … or …` dont toutes les vues ont une règle écrite
/// comme condition ne répond à aucun visiteur sans compte. `check` le note,
/// avec la correction ; pas quand l'`or` finit par une vue `public`.
#[test]
fn an_or_of_conditional_rules_is_noted_for_anonymous_visitors() {
    let views = |last: &str| {
        format!(
            "
view first_notes(q text = null) as
  select n.id, n.title, n.color from notes n where n.title = :q order by n.title, n.id limit 10;
policy first_notes: exists (select 1 from notes m where m.owner = session.user_id);
view other_notes(q text = null) as
  select n.id, n.title, n.color from notes n where n.title <> :q order by n.title, n.id limit 10 scan (notes);
policy other_notes: {last};
page \"/list\" (q text = null) load notes = first_notes(q => :q) or other_notes(q => :q) render \"home.html\";
"
        )
    };
    let noted = |last: &str| {
        let res = check(&app(&views(last), HOME, TOML));
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        res.program
            .unwrap()
            .role_notes
            .into_iter()
            .find(|n| n.contains("page \"/list\""))
    };
    let note = noted("exists (select 1 from notes m where m.owner = session.user_id)").expect("noted");
    assert!(note.contains("`first_notes` or `other_notes`"), "{note}");
    assert!(
        note.contains("implies `authenticated`") && note.contains("end the `or` with one `public` view"),
        "{note}"
    );
    // Rapport n° 80, M1 : la correction ne propose plus deux vues `public`
    // dans un `or` (E0607).
    assert!(!note.contains("make the rules `public`"), "{note}");
    assert_eq!(noted("public"), None);
    assert_eq!(noted("authenticated"), None);
    // Rapport n° 80, m3 : pas de note quand la page exige déjà un compte.
    let cond = "exists (select 1 from notes m where m.owner = session.user_id)";
    for gate in [
        views(cond).replace(
            "page \"/list\" (q text = null)",
            "page \"/list\" (q text = null) authenticated",
        ),
        views(cond).replace(
            "render \"home.html\";",
            "load more = first_notes(q => :q) render \"home.html\";",
        ),
    ] {
        let res = check(&app(&gate, HOME, TOML));
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        let notes = res.program.unwrap().role_notes;
        assert!(!notes.iter().any(|n| n.contains("page \"/list\"")), "{notes:?}");
    }
}
