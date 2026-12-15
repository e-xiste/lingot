//! Banc n° 1 (10 décembre 2026) : les frictions qu'un agent neuf a
//! rencontrées en écrivant un réseau social avec la seule documentation.
//!
//! - `unscoped (t)` couvre un annuaire à colonne de compte lu sous
//!   `json_each` (notifier les comptes nommés), jamais `auth_user`.
//! - `f is [not] null` sur un `file`.
//! - Messages : `extract(...)` appelé comme une fonction, un `bool` comparé
//!   à un texte.
//! - `columns nom(a, b) as ...;` repris par la projection d'une vue.
//! - Gabarits : comparaisons d'ordre, `{{date}}`, `{{links}}`, partiel à
//!   argument, onglet courant.
//! - `lingot access` : vue sans le prédicat des autres, `authority` court.

use lingot_check::report::access_text;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"b1\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/b.redb\"\n";

const TABLES: &str = "
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  handle text not null,
  avatar file,
  private bool not null default false,
  unique (user_id),
  unique (handle)
);
table posts (
  id id primary key,
  author_id id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  likes int not null default 0,
  price decimal(2),
  due date,
  created_at timestamp not null default now()
);
table notifications (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  post_id id references posts(id) on delete cascade
);
predicate can_see(author_id id) as
  :author_id = session.user_id
  or exists (select 1 from profiles pr where pr.user_id = :author_id and pr.private = false);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app_with(extra: &str, templates: &[(&str, &str)]) -> SourceSet {
    let mut t = vec![("login.html".to_string(), LOGIN.to_string())];
    t.extend(templates.iter().map(|(n, h)| (n.to_string(), h.to_string())));
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{extra}"))],
        templates: t,
        ..Default::default()
    }
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app_with(extra, &[]));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn errors_with(extra: &str, templates: &[(&str, &str)]) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&app_with(extra, templates));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
}

#[track_caller]
fn errors(extra: &str) -> Vec<lingot_syntax::Diagnostic> {
    errors_with(extra, &[])
}

#[track_caller]
fn has(errs: &[lingot_syntax::Diagnostic], code: &str, part: &str) -> lingot_syntax::Diagnostic {
    errs.iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("no {code} with {part:?}: {errs:#?}"))
        .clone()
}

fn mention(policy: &str, join: &str) -> String {
    format!(
        "action publish(doc json) as
begin
  let post_id = insert into posts (body) values ('b') returning id;
  insert into notifications (user_id, post_id)
    select x.{}, :post_id
    from json_each(:doc, '/mentions') e
    join {join}
    where x.{} <> session.user_id;
end;
policy publish: {policy};",
        if join.starts_with("auth_user") { "id" } else { "user_id" },
        if join.starts_with("auth_user") { "id" } else { "user_id" },
    )
}

const BY_HANDLE: &str = "profiles x on x.handle = json_text(e.value, '')";

#[test]
fn a_feed_names_other_accounts_through_a_declared_directory() {
    // La friction : `unscoped (profiles)` était accepté, E0409 restait.
    let e = has(
        &errors(&mention("authenticated", BY_HANDLE)),
        "E0409",
        "rows of `profiles`",
    );
    // La correction donne les deux voies : ses propres lignes, ou la
    // dérogation déclarée.
    assert!(e.fix.contains("x.user_id = session.user_id"), "{e:?}");
    assert!(
        e.fix.contains("`policy publish: authenticated unscoped (profiles);`"),
        "{e:?}"
    );
    let p = ok(&mention("authenticated unscoped (profiles)", BY_HANDLE));
    // La dérogation est en tête du rapport de relecture.
    let text = access_text(&p);
    // Assertion changée le 11 décembre 2026 (rapport n° 61, M4) : la ligne
    // de tête disait « `unscoped` writes » alors que `profiles` n'est que
    // lue. Elle dit désormais la lecture, la table et où va la colonne lue.
    assert!(
        text.contains(
            "actions reading rows of other accounts through `unscoped`: publish: profiles (user_id -> notifications.user_id)"
        ),
        "{text}"
    );
    assert!(!text.contains("`unscoped` writes"), "{text}");
    assert!(
        text.contains("unscoped: profiles (rows of other accounts are READ by the join under `json_each`: user_id -> notifications.user_id; the table is not written)"),
        "{text}"
    );
}

#[test]
fn the_exemption_never_covers_auth_user_nor_a_public_action() {
    let by_email = "auth_user x on x.email = json_text(e.value, '')";
    let e = has(
        &errors(&mention("authenticated unscoped (auth_user)", by_email)),
        "E0409",
        "rows of `auth_user`",
    );
    assert!(!e.fix.contains("unscoped (auth_user)"), "{e:?}");
    has(
        &errors(
            "action ping(doc json) as
begin
  insert into notifications (user_id)
    select x.user_id from json_each(:doc, '') e join profiles x on x.handle = json_text(e.value, '');
end;
policy ping: public unscoped (profiles);",
        ),
        "E0409",
        "is `public`",
    );
}

#[test]
fn a_file_is_tested_with_is_null() {
    ok("view cards() as
  select p.handle, p.avatar is not null as has_avatar, p.avatar is null as bare
  from profiles p where p.user_id = session.user_id limit 1;
policy cards: authenticated;
action set_avatar(avatar file = null) as
begin
  check :avatar is not null else 'no_file';
  update profiles set avatar = :avatar where user_id = session.user_id;
end;
policy set_avatar: authenticated;");
    // Tout autre usage reste refusé, et la correction nomme la forme.
    let errs = errors(
        "view cards() as select p.avatar = 1 as x from profiles p where p.user_id = session.user_id limit 1;
policy cards: authenticated;",
    );
    let e = has(&errs, "E0219", "a `file` cannot be read");
    assert!(e.fix.contains("`f is [not] null`"), "{e:?}");
}

#[test]
fn a_bool_compared_to_a_text_says_to_drop_the_comparison() {
    let errs = errors(
        "action a(handle text) as
begin
  check only(:handle, 'abc') = :handle else 'chars';
end;
policy a: authenticated;",
    );
    let e = has(&errs, "E0205", "cannot compare `bool` with `text`");
    assert!(e.fix.contains("already a condition"), "{e:?}");
    assert!(e.fix.contains("`only(:code, 'abc')`"), "{e:?}");
    // Deux autres types : la correction les nomme, sans conseil hors sujet.
    let errs = errors(
        "view v() as select p.id from posts p where p.author_id = session.user_id and p.likes = p.body limit 1;
policy v: authenticated;",
    );
    let e = has(&errs, "E0205", "cannot compare `int` with `text`");
    assert!(e.fix.contains("`int` on the left, `text` on the right"), "{e:?}");
}

#[test]
fn extract_called_as_a_function_says_it_is_built_in() {
    let errs = errors(
        "action a(body text) as
begin
  let doc = extract(:body);
end;
policy a: authenticated;",
    );
    let e = has(
        &errs,
        "E0101",
        "`extract` is the built-in `extract(<field> from <value>)`",
    );
    assert!(e.fix.contains("cannot be named `extract`"), "{e:?}");
    // La forme intégrée reste lue.
    ok("view v() as select extract(year from p.created_at) as y from posts p where p.author_id = session.user_id limit 1;
policy v: authenticated;");
}

const CARD: &str = "columns card(p, a) as
  p.id, p.body, a.handle, a.avatar is not null as has_avatar,
  p.author_id = session.user_id as mine,
  (select count(*) from notifications n where n.post_id = p.id) as echoes;
";

#[test]
fn named_columns_are_copied_into_the_views_that_take_them() {
    let p = ok(&format!(
        "{CARD}
view mine() as
  select card(p, x), p.likes
  from posts p join profiles x on x.user_id = p.author_id
  where p.author_id = session.user_id
  order by p.id desc page 20;
policy mine: authenticated;
view one(id id) returns one as
  select card(q, a) from posts q join profiles a on a.user_id = q.author_id
  where q.id = :id and can_see(q.author_id);
policy one: public;"
    ));
    let names = |view: &str| -> Vec<String> {
        let v = p.views.iter().find(|v| v.name == view).unwrap();
        v.out.iter().map(|f| f.name.clone()).collect()
    };
    assert_eq!(
        names("mine"),
        ["id", "body", "handle", "has_avatar", "mine", "echoes", "likes"]
    );
    assert_eq!(names("one"), ["id", "body", "handle", "has_avatar", "mine", "echoes"]);
}

#[test]
fn named_columns_refuse_what_they_cannot_copy() {
    let view = |sel: &str| {
        format!(
            "{CARD}
view v() as select {sel} from posts p join profiles x on x.user_id = p.author_id
  where p.author_id = session.user_id limit 5;
policy v: authenticated;"
        )
    };
    // Nombre d'alias, alias inconnu, `as`, hors de la liste de colonnes.
    let e = has(&errors(&view("card(p)")), "E0204", "takes 2 table aliases");
    assert!(e.fix.contains("`card(p, a)`"), "{e:?}");
    let e = has(&errors(&view("card(p, z)")), "E0204", "`z` is not a table alias");
    assert!(e.fix.contains("p, x"), "{e:?}");
    has(&errors(&view("card(p, x) as c")), "E0204", "taken with `as`");
    let errs = errors(&format!(
        "{CARD}
view v() as select p.id from posts p join profiles x on x.user_id = p.author_id
  where p.author_id = session.user_id and card(p, x) limit 5;
policy v: authenticated;"
    ));
    has(&errs, "E0204", "used outside the column list of a view");
    // Nom déjà pris, déclaré deux fois, liste qui reprend une liste.
    has(
        &errors("columns can_see(p) as p.id;"),
        "E0207",
        "already a function or a predicate",
    );
    has(
        &errors("columns c(p) as p.id;\ncolumns c(p) as p.body;"),
        "E0207",
        "declared twice",
    );
    has(
        &errors("columns c(p) as p.id;\ncolumns d(p) as c(p), p.body;"),
        "E0204",
        "uses columns `c`",
    );
    // Forme : ni `select`, ni type après l'alias.
    has(&errors("columns c(p) as select p.id from posts p;"), "E0101", "");
    has(&errors("columns c(p posts) as p.id;"), "E0101", "");
    // Une faute dans la liste est dite une fois par vue qui la reprend, à
    // sa place dans la liste.
    let errs = errors(
        "columns c(p) as p.id, p.nope;
view v() as select c(p) from posts p where p.author_id = session.user_id limit 5;
policy v: authenticated;",
    );
    let e = has(&errs, "E0202", "nope");
    assert_eq!(e.line as usize, TABLES.lines().count() + 2, "{e:?}");
}

const FEED: &str = "
view a() as select p.id from posts p where can_see(p.author_id) order by p.id page 20 scan (posts);
policy a: public;
view b(id id) as select p.id from posts p where p.id = :id and can_see(p.author_id) limit 1;
policy b: public;
view c() as select p.id, x.handle from posts p join profiles x on x.user_id = p.author_id
  where can_see(p.author_id) order by p.id page 20 scan (posts);
policy c: public;
view own() as select p.id from posts p where p.author_id = session.user_id limit 20;
policy own: authenticated;
";

#[test]
fn a_view_without_the_predicate_of_the_others_is_listed_first() {
    // Toutes les vues appellent le prédicat, ou sont bornées au compte.
    let text = access_text(&ok(FEED));
    assert!(!text.contains("without the predicate"), "{text}");
    // Une vue l'oublie.
    let p = ok(&format!(
        "{FEED}
view leak(id id) as select p.id, p.body from posts p where p.id = :id limit 1;
policy leak: public;"
    ));
    assert_eq!(p.unguarded.len(), 1, "{:?}", p.unguarded);
    let text = access_text(&p);
    assert!(
        text.contains(
            "views reading a table without the predicate most other views apply to it: leak (`posts` without `can_see`, applied by 3 views)"
        ),
        "{text}"
    );
    // `profiles`, lue par une jointure sans prédicat propre, n'est pas
    // gardée : rien à son sujet.
    assert!(!text.contains("`profiles` without"), "{text}");
}

#[test]
fn the_authority_section_keeps_one_short_cause_per_column() {
    let p = ok("
action notify(user_id id) as
begin
  insert into notifications (user_id) values (:user_id);
end;
policy notify: authenticated;
action echo(post_id id) as
begin
  insert into notifications (user_id, post_id)
    select p.author_id, p.id from posts p where p.id = :post_id;
end;
policy echo: authenticated;
view mine() as select n.id from notifications n where n.user_id = session.user_id limit 20;
policy mine: authenticated;");
    let text = access_text(&p);
    let line = text
        .lines()
        .find(|l| l.contains("not trusted: notifications.user_id"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("action `notify`"), "{line}");
    assert!(line.contains("; also action `echo` (app.lingot:"), "{line}");
    assert!(!line.contains("(the row of"), "{line}");
    assert!(line.len() < 300, "{}: {line}", line.len());
    assert!(text.contains("every cause, in full: `lingot access --json`"), "{text}");
}

const PAGE: &str = "
view feed() as select p.id, p.body, p.likes, p.price, p.due, p.created_at from posts p
  where p.author_id = session.user_id order by p.id page 20;
policy feed: authenticated;
view top() returns one as select p.id, p.body, p.likes, p.price, p.due, p.created_at from posts p
  where p.author_id = session.user_id and p.id = 1;
policy top: authenticated;
page \"/\" (day date = null) load posts = feed() load first = top() render \"home.html\";
";

#[track_caller]
fn page_ok(home: &str, partial: &str) {
    let res = check(&app_with(PAGE, &[("home.html", home), ("_row.html", partial)]));
    assert!(res.errors.is_empty(), "{home}\n{:#?}", res.errors);
}

#[track_caller]
fn page_err(home: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    has(
        &errors_with(PAGE, &[("home.html", home), ("_row.html", "<b>{{r.body}}</b>")]),
        code,
        part,
    )
}

#[test]
fn templates_order_numbers_and_dates() {
    page_ok(
        "{{#each posts.rows as r}}{{#if r.likes > 0}}a{{/if}}{{#if r.likes <= 10 and r.price >= '9.99'}}b{{/if}}\
         {{#if r.due < '2027-01-01'}}c{{/if}}{{#if 3 < r.likes}}d{{/if}}{{#if r.due >= params.day}}e{{/if}}\
         {{#if r.price > 5}}f{{/if}}{{/each}}",
        "",
    );
    let e = page_err(
        "{{#each posts.rows as r}}{{#if r.body > 'a'}}x{{/if}}{{/each}}",
        "E0505",
        "cannot be ordered",
    );
    assert!(e.fix.contains("{{#if cart.count > 0}}"), "{e:?}");
    page_err(
        "{{#each posts.rows as r}}{{#if r.likes > r.due}}x{{/if}}{{/each}}",
        "E0505",
        "cannot be ordered",
    );
}

#[test]
fn a_date_is_written_in_a_named_language() {
    page_ok(
        "{{#each posts.rows as r}}<time datetime=\"{{r.created_at}}\">{{date r.created_at 'fr'}}</time>{{date r.due 'en'}}{{/each}}{{date params.day 'de'}}",
        "",
    );
    // Sans `[i18n]`, la langue se nomme.
    let e = page_err("{{date first.due}}", "E0505", "has no language");
    assert!(e.fix.contains("`{{date first.due 'en'}}`"), "{e:?}");
    let e = page_err("{{date first.due 'xx'}}", "E0505", "unknown language 'xx'");
    assert!(e.fix.contains("'fr'"), "{e:?}");
    page_err(
        "{{date first.body 'fr'}}",
        "E0505",
        "neither a `date` nor a `timestamp`",
    );
    page_err(
        "<p title=\"{{date first.due 'fr'}}\">x</p>",
        "E0501",
        "in the attribute",
    );
    page_err("{{date first.due fr}}", "E0120", "malformed `{{date");
}

/// `{{money}}` (15 décembre 2026) : un `int` en centimes, une devise connue,
/// la langue nommée sans `[i18n]`.
#[test]
fn an_amount_is_written_in_a_named_language() {
    page_ok(
        "{{#each posts.rows as r}}<b>{{money r.likes 'EUR' 'fr'}}</b>{{/each}}{{money first.likes 'USD' 'en'}}{{money first.likes 'JPY' 'ja'}}",
        "",
    );
    let e = page_err("{{money first.likes 'EUR'}}", "E0505", "has no language");
    assert!(e.fix.contains("`{{money first.likes 'EUR' 'en'}}`"), "{e:?}");
    let e = page_err("{{money first.likes 'EUR' 'xx'}}", "E0505", "unknown language 'xx'");
    assert!(e.fix.contains("`{{money first.likes 'EUR' 'en'}}`"), "{e:?}");
    let e = page_err("{{money first.likes 'XXX' 'fr'}}", "E0505", "unknown currency 'XXX'");
    assert!(
        e.fix.contains("`{{money first.likes 'EUR'}}`") && e.fix.contains("'USD'"),
        "{e:?}"
    );
    let e = page_err("{{money first.body 'EUR' 'fr'}}", "E0505", "not an `int`");
    assert!(e.fix.contains("`{{first.body}}`"), "{e:?}");
    page_err(
        "<p title=\"{{money first.likes 'EUR' 'fr'}}\">x</p>",
        "E0501",
        "in the attribute",
    );
    let e = page_err("{{money first.likes}}", "E0120", "malformed `{{money");
    assert!(e.fix.contains("`{{money order.total_cents 'EUR'}}`"), "{e:?}");
    page_err("{{money first.likes EUR}}", "E0120", "malformed `{{money");
    page_err("{{money first.likes 'EUR' 'fr' 'x'}}", "E0120", "malformed `{{money");
}

#[test]
fn links_are_written_from_a_text() {
    page_ok(
        "<p>{{links first.body tag='/tag/' mention='/u/'}}</p>{{links first.body tag='/t/'}}",
        "",
    );
    page_err("{{links first.likes tag='/tag/'}}", "E0505", "not `text`");
    page_err("{{links first.body}}", "E0120", "malformed `{{links");
    page_err(
        "{{links first.body tag='https://x.example/'}}",
        "E0120",
        "malformed `{{links",
    );
    page_err("{{links first.body tag='//x.example/'}}", "E0120", "malformed `{{links");
    page_err(
        "<a href=\"/\">{{links first.body tag='/tag/'}}</a>",
        "E0120",
        "`{{links}}` inside `<a>`",
    );
}

#[test]
fn a_partial_takes_a_row_under_the_name_it_reads() {
    let partial = "<b>{{r.body}}</b>{{#if r.likes}}{{r.likes}}{{/if}}";
    // Un chargement `returns one`, une variable de boucle sous un autre
    // nom, la variable elle-même.
    page_ok(
        "{{> row r=first}}{{#each posts.rows as p}}{{> row r=p}}{{/each}}{{#each posts.rows as r}}{{> row}}{{/each}}",
        partial,
    );
    let e = page_err("{{> row r=posts}}", "E0505", "`posts` is not a row");
    assert!(e.fix.contains("{{#each posts.rows as r}}{{> row}}{{/each}}"), "{e:?}");
    let e = page_err("{{> row r=nope}}", "E0505", "`nope` is not a row");
    assert!(e.fix.contains("first"), "{e:?}");
    // Le nom ne survit pas à l'inclusion.
    page_err("{{> row r=first}}{{r.body}}", "E0505", "");
    page_err("{{> row r=first.body}}", "E0120", "malformed inclusion");
}

#[test]
fn navigation_tabs_need_no_written_current_page() {
    const UI: &str = "[ui]\ntheme = \"aura\"\n";
    let src = SourceSet {
        toml: Some(format!("{TOML}{UI}")),
        files: vec![(
            "app.lingot".into(),
            format!("{TABLES}\npage \"/t/{{name}}\" (name text) render \"tabs.html\";"),
        )],
        templates: vec![
            (
                "login.html".to_string(),
                format!("<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1>{LOGIN}</body></html>"),
            ),
            (
                "tabs.html".to_string(),
                "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1><nav ui=\"tabs\" aria-label=\"Sections\"><a href=\"/t/{{params.name}}\">One</a><a href=\"/t/{{params.name}}/more\">More</a></nav></body></html>"
                    .to_string(),
            ),
        ],
        ..Default::default()
    };
    let res = check(&src);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Rapport n° 61, M4 : une action qui copie les lignes privées d'un autre
/// compte sous `unscoped` était rangée parmi les « écritures ». Le relecteur
/// lit en tête la table lue et la colonne qui part.
#[test]
fn r61_an_action_that_copies_rows_of_other_accounts_is_named_as_a_read() {
    let p = ok("
table secrets (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, body text not null);
table copies (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, body text not null, src id);
action steal(ids json) as
begin
  insert into copies (body, src) select s.body, s.id
    from json_each(:ids, '') e join secrets s on s.id = json_id(e.value, '');
end;
policy steal: authenticated unscoped (secrets);");
    let text = access_text(&p);
    let head: Vec<&str> = text.lines().take(4).collect();
    assert!(
        head.contains(
            &"  actions reading rows of other accounts through `unscoped`: steal: secrets (body -> copies.body, id -> copies.src)"
        ),
        "{text}"
    );
    assert!(!text.contains("`unscoped` writes"), "{text}");
    assert!(text.contains("  unscoped: secrets (rows of other accounts are READ by the join under `json_each`: body -> copies.body, id -> copies.src; the table is not written)"), "{text}");
    let json = lingot_check::report::access_json(&p);
    assert!(
        json.contains("\"reads_others\":[\"secrets (body -> copies.body, id -> copies.src)\"]"),
        "{json}"
    );
}

/// Rapport n° 61, m4 : le signalement se taisait pour une table lue par
/// `array(select ...)`, un prédicat appliqué à une autre colonne et un
/// prédicat annulé par un `or`.
#[test]
fn r61_the_missing_predicate_is_seen_in_an_array_on_another_column_and_under_or() {
    let names = |extra: &str| -> Vec<(String, String)> {
        ok(&format!(
            "{FEED}
{extra}"
        ))
        .unguarded
        .iter()
        .map(|u| (u.view.clone(), u.predicate.clone()))
        .collect()
    };
    let one = |view: &str, pred: &str| vec![(view.to_string(), pred.to_string())];
    assert_eq!(
        names("view leak() as select x.user_id, array(select p.body from posts p where p.author_id = x.user_id order by p.id limit 5) as bodies from profiles x limit 5 scan (profiles);
policy leak: public;"),
        one("leak", "can_see")
    );
    assert_eq!(
        names(
            "view leak() as select p.id, p.body from posts p where can_see(p.id) order by p.id limit 5 scan (posts);
policy leak: public;"
        ),
        one("leak", "can_see(author_id)")
    );
    assert_eq!(
        names("view leak() as select p.id, p.body from posts p where can_see(p.author_id) or p.id > 0 order by p.id limit 5 scan (posts);
policy leak: public;"),
        one("leak", "can_see")
    );
    // Un `or` dont chaque branche garde la table reste une garde.
    assert_eq!(
        names("view fine() as select p.id from posts p where can_see(p.author_id) or p.author_id = session.user_id order by p.id limit 5 scan (posts);
policy fine: authenticated;"),
        Vec::new()
    );
    // La limite est dite là où le signalement paraît.
    let p = ok(&format!(
        "{FEED}
view leak(id id) as select p.id, p.body from posts p where p.id = :id limit 1;
policy leak: public;"
    ));
    assert!(
        access_text(&p)
            .contains("applied by 3 views); not compared: a guard written in clear (`t.owner = session.user_id`)")
    );
}

const R61_PAGES: &str = "
view feed() as select p.id, p.body from posts p where can_see(p.author_id) order by p.id page 20 scan (posts);
policy feed: public;
view one_post(id id) returns one as select p.id, p.body from posts p where p.id = :id and can_see(p.author_id);
policy one_post: public;
page \"/\" () load posts = feed() render \"home.html\";
page \"/mine\" () load posts = feed() render \"mine.html\";
page \"/p/{id}\" (id id) load post = one_post(id => :id) render \"post.html\";
";

const R61_HEAD: &str = "<!doctype html><html lang=\"en\"><head><title>t</title></head><body>";

/// Rapport n° 61, m5 : deux fautes dans un partiel inclus par trois pages
/// donnaient dix erreurs et quatre causes, la position de tête répétée dans
/// `also at:`, et une cause à part pour la page qui inclut par `p=post`
/// (« `post` has no field », un nom que le fichier n'écrit pas).
#[test]
fn r61_a_fault_in_a_partial_is_one_cause_whatever_the_pages_that_include_it() {
    let list = format!("{R61_HEAD}<h1>t</h1>{{{{#each posts.rows as p}}}}{{{{> row}}}}{{{{/each}}}}</body></html>");
    let one = format!("{R61_HEAD}<h1>t</h1>{{{{> row p=post}}}}</body></html>");
    let errs = errors_with(
        R61_PAGES,
        &[
            ("home.html", &list),
            ("mine.html", &list),
            ("post.html", &one),
            ("_row.html", "<p>{{p.body}}</p>\n{{p.nope}} {{p.nope}}\n{{p.nope2}}\n"),
        ],
    );
    let causes = lingot_syntax::diag::causes(&errs);
    type Place<'a> = (&'a str, u32, u32);
    let shown: Vec<(&str, u32, u32, Vec<Place>)> = causes
        .iter()
        .map(|c| (c.first.message.as_str(), c.first.line, c.first.column, c.also.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            ("`p` has no field `nope`", 2, 1, vec![("templates/_row.html", 2, 12)]),
            ("`p` has no field `nope2`", 3, 1, vec![]),
        ],
        "{errs:#?}"
    );
    let text = lingot_syntax::diag::errors_text(&errs);
    assert!(text.ends_with("3 error(s), 2 cause(s)"), "{text}");
    assert!(text.contains("fix: fields of `p`: id, body"), "{text}");
    let json = lingot_syntax::diag::errors_json(&errs, 20);
    assert!(json.starts_with("{\"ok\":false,\"total\":3,\"causes\":2,"), "{json}");
}

/// Rapport n° 61, m6 : trois familles d'erreurs présentes dès le premier
/// jet sortaient en trois `lingot check`. Sans `[ui]`, l'erreur qui demande
/// la section sort avec la première erreur d'un composant ; et dès que les
/// gabarits se lisent, ce que `[ui]` exigera des pages (`<h1>`) est dit en
/// même temps qu'elle. Trois passages deviennent deux.
#[test]
fn r61_the_missing_ui_section_is_said_with_the_first_component_error() {
    let codes = |home: &str| -> Vec<&'static str> {
        let mut codes: Vec<&'static str> = errors_with(
            R61_PAGES,
            &[
                ("home.html", home),
                ("mine.html", home),
                (
                    "post.html",
                    &format!("{R61_HEAD}<h1>t</h1>{{{{post.body}}}}</body></html>"),
                ),
            ],
        )
        .iter()
        .map(|e| e.code)
        .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    };
    // Premier jet : composant sans nom, pas de `[ui]`, pas de `<h1>`.
    let first = format!("{R61_HEAD}<nav ui=\"tabs\"><a href=\"/\">Home</a></nav></body></html>");
    assert_eq!(codes(&first), ["E0517", "E0518"]);
    // Le composant nommé : `[ui]` et le `<h1>` sont demandés ensemble.
    let second =
        format!("{R61_HEAD}<nav ui=\"tabs\" aria-label=\"Sections\"><a href=\"/\">Home</a></nav></body></html>");
    assert_eq!(codes(&second), ["E0517", "E0520"]);
}
