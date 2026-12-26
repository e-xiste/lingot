//! Rapport de test n° 69 (14 décembre 2026) : ce que `lingot check` dit
//! d'un graphique mal placé, d'une borne dépassée par une vue paginée, d'un
//! partiel jamais inclus ; et, pour le contrôle des écritures, la valeur lue
//! sur la ligne que la règle prouve (forme (R)).

use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"shop\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table sales (id id primary key, label text not null, region text, amount int not null);
view sales() as select s.id, s.label, s.region, s.amount from sales s order by s.id limit 200 scan (sales);
policy sales: public;
view wide() as
  select s.id, s.label, s.amount from sales s order by s.id page 20 max 1000 scan (sales);
policy wide: public;
view total() returns one as select count(*) as n from sales s scan (sales);
policy total: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (cursor text = null, limit int = null)
  load sales = sales()
  load wide = wide(limit => :limit, cursor => :cursor)
  load one = total()
  render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>";

const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";

const POINTS: &str = "{{#each sales.rows as s}}<data data-x=\"{{s.label}}\" data-y=\"{{s.amount}}\"></data>{{/each}}";

fn figure(attrs: &str, points: &str) -> String {
    format!(
        "<figure ui=\"chart bar\" lang=\"en\" aria-label=\"Sales\" data-chart-labels=\"Product|Sales|Data|No sale yet\"{attrs}>{points}</figure>"
    )
}

fn spark() -> String {
    "<span ui=\"chart sparkline\" aria-label=\"Sales, rising\">{{#each sales.rows as s}}<data data-y=\"{{s.amount}}\"></data>{{/each}}</span>".into()
}

fn run_with(home: &str, more: &[(&str, &str)]) -> Checked {
    let mut templates = vec![
        ("base.html".to_string(), BASE.to_string()),
        ("home.html".to_string(), format!("<h1>Sales</h1>{home}")),
        ("login.html".to_string(), LOGIN.to_string()),
    ];
    templates.extend(more.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates,
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn run(home: &str) -> Checked {
    run_with(home, &[])
}

fn ok(home: &str) {
    let res = run(home);
    assert!(res.errors.is_empty(), "{home}: {:?}", res.errors);
}

fn refused(home: &str, code: &str, msg: &str) -> String {
    let res = run(home);
    let e = res.errors.first().unwrap_or_else(|| panic!("no error for {home}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{:?}", res.errors);
    e.fix.clone()
}

/// A-m10 : là où un navigateur n'écrit pas d'élément, ou d'où il sort un
/// bloc, un graphique est refusé.
#[test]
fn a_chart_is_refused_where_a_browser_would_not_draw_it() {
    let f = figure("", POINTS);
    refused(
        &format!(
            "<form><label>Q <textarea name=\"q\">{}</textarea></label></form>",
            spark()
        ),
        "E0549",
        "a `ui=\"chart\"` inside `<textarea>`",
    );
    refused(
        &format!(
            "<label>S <select name=\"s\"><option>{}</option></select></label>",
            spark()
        ),
        "E0549",
        "a `ui=\"chart\"` inside `<select>`",
    );
    let fix = refused(
        &format!("<table><tbody><tr>{f}</tr></tbody></table>"),
        "E0549",
        "a `ui=\"chart\"` right inside `<tr>`",
    );
    assert!(
        fix.contains("`<td><figure ui=\"chart\" ...>...</figure></td>`"),
        "{fix}"
    );
    let fix = refused(
        &format!("<p>{f}</p>"),
        "E0549",
        "a `<figure ui=\"chart\">` inside `<p>`",
    );
    assert!(fix.contains("after the closing `</p>`"), "{fix}");
    refused(
        &format!("<h2>{f}</h2>"),
        "E0549",
        "a `<figure ui=\"chart\">` inside `<h2>`",
    );
    // Les corrections dites compilent : dans une cellule, après le
    // paragraphe ; un sparkline tient dans une phrase, un titre, une cellule.
    ok(&format!("<table><tbody><tr><td>{f}</td></tr></tbody></table>"));
    ok(&format!("<p>Sales</p>{f}"));
    ok(&format!("<p>Trend {}</p>", spark()));
    ok(&format!("<h2>Trend {}</h2>", spark()));
    ok(&format!("<div class=\"flex gap-4\">{f}{f}</div>"));
    ok(&format!("<ul><li>{f}</li></ul>"));
}

/// A-m10 : un nom qui ne nomme rien, une valeur qui n'est pas de la ligne,
/// un point hors de tout graphique.
#[test]
fn a_chart_names_an_element_and_reads_its_row() {
    let named = figure("", POINTS).replace(" aria-label=\"Sales\"", " aria-labelledby=\"nope\"");
    refused(&named, "E0518", "`aria-labelledby` names no element of the template");
    ok(&format!("<h2 id=\"nope\">By product</h2>{named}"));
    let fix = refused(
        &figure("", &POINTS.replace("{{s.amount}}", "{{one.n}}")),
        "E0549",
        "`data-y` reads `one.n`, which is not a value of the row `s`",
    );
    assert!(fix.contains("`data-y=\"{{s.<column>}}\"`"), "{fix}");
    refused(
        &figure("", &POINTS.replace("></data>", " data-series=\"{{one.n}}\"></data>")),
        "E0549",
        "`data-series` reads `one.n`, which is not a value of the row `s`",
    );
    refused(
        "<p>Lost <data data-x=\"a\" data-y=\"1\"></data></p>",
        "E0549",
        "the point of a chart outside a `ui=\"chart\"`",
    );
    // `<data>` reste l'élément HTML d'une valeur.
    ok("<p>Price <data value=\"12\">twelve</data></p>");
}

/// A-m11 : le message nomme ce qui est écrit.
#[test]
fn the_message_names_the_else_half_and_the_second_loop() {
    refused(
        &figure("", &POINTS.replace("{{/each}}", "{{else}}<p>none</p>{{/each}}")),
        "E0549",
        "`{{else}}` in the loop of a `ui=\"chart\"`",
    );
    refused(
        &figure("", &format!("{POINTS}{POINTS}")),
        "E0549",
        "a second `{{#each}}` in a `ui=\"chart\"`",
    );
    refused(
        &figure(
            "",
            &POINTS.replace("></data>", "></data><data data-y=\"{{s.amount}}\"></data>"),
        ),
        "E0549",
        "a second `<data>` in the loop of a `ui=\"chart\"`",
    );
}

/// A-m1 : une vue paginée se juge par le plus de lignes qu'une page rend ;
/// la borne déclarée ne dépasse pas celle d'une vue. A-M2 : le sixième
/// texte.
#[test]
fn a_paged_view_is_bounded_like_a_limit() {
    let paged = POINTS.replace("sales.rows", "wide.rows");
    let fix = refused(
        &figure("", &paged),
        "E0549",
        "the view of this chart returns up to 1000 rows a page, the chart draws 500 points at most",
    );
    assert!(
        fix.contains("`data-chart-max=\"1000\"`") && fix.contains("`page ... max`"),
        "{fix}"
    );
    ok(&figure(" data-chart-max=\"1000\"", &paged));
    let fix = refused(
        &figure(" data-chart-max=\"1001\"", &paged),
        "E0549",
        "`data-chart-max` is not a number of points",
    );
    assert!(
        fix.contains("from 1 to 1000") && fix.contains("`data-chart-max=\"1000\"`"),
        "{fix}"
    );
    let six = figure("", POINTS).replace("No sale yet", "No sale yet|Other|Not set");
    ok(&six);
    refused(
        &six.replace("Not set", "Not set|More"),
        "E0518",
        "`data-chart-labels` names 7 texts, a chart takes 4 to 6",
    );
}

/// A-m13 : un partiel qu'aucun gabarit n'inclut n'ajoute rien à la feuille ;
/// inclus, il y entre.
#[test]
fn a_partial_never_included_adds_nothing_to_the_sheet() {
    let partial = ("_chart.html", figure("", POINTS).replace("chart bar", "chart line"));
    let size = |home: &str, more: &[(&str, &str)]| {
        let res = run_with(home, more);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        let css = String::from_utf8(res.program.expect("a program").stylesheet.expect("a sheet").css).unwrap();
        (css.len(), css.contains(".ui-chart"))
    };
    let (bare, has) = size("<p>Hello</p>", &[]);
    assert!(!has);
    assert_eq!(size("<p>Hello</p>", &[(partial.0, &partial.1)]), (bare, false));
    let (with, has) = size("<p>Hello</p>{{> chart}}", &[(partial.0, &partial.1)]);
    assert!(has && with > bare + 3_000, "{with} against {bare}");
    // Il reste vérifié : sa faute est dite.
    let broken = partial.1.replace(" aria-label=\"Sales\"", "");
    let res = run_with("<p>Hello</p>", &[(partial.0, &broken)]);
    assert_eq!(res.errors.first().map(|e| e.code), Some("E0518"), "{:?}", res.errors);
}

// ---- Lot B : contrôle des écritures ----

const BOARDS: &str = "
table boards (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, name text not null);
table members (id id primary key, board_id id not null references boards(id) on delete cascade, user_id id not null references auth_user(id) on delete cascade, unique (board_id, user_id));
table lists (id id primary key, board_id id not null references boards(id) on delete cascade, name text not null);
table cards (id id primary key, list_id id not null references lists(id) on delete cascade, title text not null);
table requests (id id primary key, board_id id not null references boards(id) on delete cascade, other_board id references boards(id) on delete cascade, user_id id not null default session.user_id references auth_user(id) on delete cascade, unique (board_id, user_id));
predicate owns(board_id id) as exists (select 1 from boards b where b.id = :board_id and b.owner = session.user_id);
predicate can_card(card_id id) as exists (select 1 from cards c join lists l on l.id = c.list_id join members m on m.board_id = l.board_id where c.id = :card_id and m.user_id = session.user_id);
action new_board(name text) as begin let b = insert into boards (name) values (:name) returning id; insert into members (board_id, user_id) values (:b, session.user_id); end;
policy new_board: authenticated;
action edit_card(card_id id, title text) as begin update cards set title = :title where id = :card_id; end;
policy edit_card: can_card(:card_id);
action ask(board_id id, other id = null) as begin insert into requests (board_id, other_board) values (:board_id, :other) on conflict do nothing; end;
policy ask: authenticated;
";

const COPY: &str = "insert into members (board_id, user_id) select r.board_id, r.user_id from requests r where r.id = :req on conflict do nothing; delete from requests where id = :req;";

fn boards(approve: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&SourceSet {
        toml: Some("name = \"b\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/b.redb\"\n".into()),
        files: vec![("app.lingot".into(), format!("{BOARDS}{approve}"))],
        templates: vec![(
            "login.html".into(),
            format!(
                "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body>{}</body></html>",
                LOGIN
                    .replace(" ui=\"label\"", "")
                    .replace(" ui=\"input\"", "")
                    .replace(" ui=\"button\"", "")
            ),
        )],
        ..Default::default()
    });
    res.errors
        .into_iter()
        .filter(|e| !(e.code == "E0508" || e.code == "E0506"))
        .collect()
}

/// B-m1 : la règle prouve, pour la ligne même que l'action lit par sa clé,
/// que la valeur recopiée désigne un tableau de l'appelant.
#[test]
fn a_value_read_on_the_row_the_policy_proves_is_safe() {
    // Par un `exists` imbriqué (le prédicat `owns`), et par une jointure.
    for rule in [
        "exists (select 1 from requests r where r.id = :req and owns(r.board_id))",
        "exists (select 1 from requests r join boards b on b.id = r.board_id where r.id = :req and b.owner = session.user_id)",
    ] {
        let errs = boards(&format!(
            "action approve(req id) as begin {COPY} end;\npolicy approve: {rule};\n"
        ));
        assert!(errs.is_empty(), "{rule}: {errs:?}");
    }
}

/// La forme (R) ne s'étend pas : chaque variante qui ne prouve pas la valeur
/// recopiée reste refusée, sur la règle qui se fie à `members.board_id`.
#[test]
fn the_proof_is_about_that_row_and_that_column() {
    let cases = [
        // Le demandeur approuve sa propre demande.
        (
            "le demandeur",
            COPY.to_string(),
            "exists (select 1 from requests r where r.id = :req and r.user_id = session.user_id)",
        ),
        // La règle prouve une autre colonne de la ligne.
        (
            "une autre colonne",
            COPY.to_string(),
            "exists (select 1 from requests r where r.id = :req and owns(r.other_board))",
        ),
        // La règle prouve une autre ligne que celle que l'action lit.
        (
            "une autre ligne",
            COPY.replace("where r.id = :req on", "where r.board_id = :b on"),
            "exists (select 1 from requests r where r.id = :req and owns(r.board_id))",
        ),
        // Une branche de la règle ne prouve rien.
        (
            "une branche libre",
            COPY.to_string(),
            "exists (select 1 from requests r where r.id = :req and owns(r.board_id)) or exists (select 1 from requests r where r.id = :req and r.user_id = session.user_id)",
        ),
        // Sous `not`.
        (
            "nié",
            COPY.to_string(),
            "not exists (select 1 from requests r where r.id = :req and owns(r.board_id))",
        ),
        // Sans règle.
        ("authenticated", COPY.to_string(), "authenticated"),
    ];
    for (name, body, rule) in cases {
        let params = if body.contains(":b ") { "req id, b id" } else { "req id" };
        let errs = boards(&format!(
            "action approve({params}) as begin {body} end;\npolicy approve: {rule};\n"
        ));
        assert!(
            errs.iter()
                .any(|e| e.code == "E0305" && e.message.contains("`members.board_id` is not trusted")),
            "{name}: {errs:?}"
        );
    }
}

const CASES: &str = "
table clients (id id primary key, user_id id not null default session.user_id references auth_user(id) on delete cascade, name text not null);
table cases (id id primary key, client_ref id references clients(id) on delete set null, staff_id id references auth_user(id) on delete set null, title text not null, hits int not null default 0);
action new_client(name text) as begin insert into clients (name) values (:name); end;
policy new_client: authenticated;
predicate my_client(client id) as exists (select 1 from clients c where c.id = :client and c.user_id = session.user_id);
action attach(case_id id, client id) as begin check my_client(:client) else 'no'; update cases set client_ref = :client where id = :case_id; end;
policy attach: authenticated unscoped (cases);
predicate manages(case_id id) as exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action rename_case(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy rename_case: manages(:case_id);
";

fn cases(more: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&SourceSet {
        toml: Some("name = \"c\"\n[data]\npath = \"data/c.redb\"\n".into()),
        files: vec![("app.lingot".into(), format!("{CASES}{more}"))],
        ..Default::default()
    });
    res.errors
}

/// B-m2 : une écriture qui pose une colonne identifiante ne se voit pas
/// proposer `unscoped` (la colonne deviendrait libre et une autre règle
/// serait refusée) ; chaque ligne proposée compile.
#[test]
fn every_line_the_fix_offers_compiles() {
    let promote = "action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;\n";
    let errs = cases(&format!("{promote}policy promote: authenticated;\n"));
    let e = errs.iter().find(|e| e.code == "E0305").expect("E0305");
    assert!(
        e.message.starts_with("action `promote` updates rows of `cases`"),
        "{e:?}"
    );
    assert!(!e.fix.contains("unscoped (cases);`"), "{}", e.fix);
    // Les lignes à coller de la correction.
    let lines: Vec<&str> = e.fix.split('`').filter(|p| p.starts_with("policy promote:")).collect();
    assert_eq!(lines.len(), 1, "{}", e.fix);
    for line in lines {
        let errs = cases(&format!("{promote}{line}\n"));
        assert!(errs.is_empty(), "{line}: {errs:?}");
    }
    // Ce que la dérogation aurait donné : un second refus, sur l'autre règle.
    let errs = cases(&format!("{promote}policy promote: authenticated unscoped (cases);\n"));
    assert!(
        errs.iter()
            .any(|e| e.code == "E0305" && e.message.contains("`rename_case`")),
        "{errs:?}"
    );
    // Une écriture qui ne pose aucune colonne identifiante garde la
    // dérogation dans sa correction, et elle compile.
    let hit = "action hit(case_id id) as begin update cases set hits = hits + 1 where id = :case_id; end;\n";
    let errs = cases(&format!("{hit}policy hit: authenticated;\n"));
    let e = errs.iter().find(|e| e.code == "E0305").expect("E0305");
    assert!(
        e.fix.contains("`policy hit: authenticated unscoped (cases);`"),
        "{}",
        e.fix
    );
    assert!(cases(&format!("{hit}policy hit: authenticated unscoped (cases);\n")).is_empty());
}

/// E0508 : la correction nomme les deux choses à écrire quand le gabarit de
/// la page de connexion manque, et elles compilent ensemble.
#[test]
fn the_login_page_fix_names_the_declaration_and_the_template() {
    // 26 décembre 2026 (#39, changement de règle) : sans comptes, la page de
    // connexion n'est plus exigée ; la vue est donc réservée aux comptes.
    let source = "table notes (id id primary key, body text not null);\nview notes() as select n.id, n.body from notes n order by n.id limit 10 scan (notes);\npolicy notes: authenticated;\npage \"/\" () load notes = notes() render \"home.html\";\n";
    let home = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>N</title></head><body><h1>Notes</h1></body></html>";
    let run = |source: &str, login: Option<&str>| {
        let mut templates = vec![("home.html".to_string(), home.to_string())];
        if let Some(l) = login {
            templates.push(("login.html".into(), l.into()));
        }
        check(&SourceSet {
            toml: Some("name = \"n\"\n[data]\npath = \"data/n.redb\"\n".into()),
            files: vec![("app.lingot".into(), source.into())],
            templates,
            ..Default::default()
        })
        .errors
    };
    let errs = run(source, None);
    let e = errs.first().expect("E0508");
    assert_eq!(e.code, "E0508", "{errs:?}");
    assert!(e.fix.starts_with("write two things: the declaration `page \"/login\" () render \"login.html\";`, and the file `templates/login.html`: `"), "{}", e.fix);
    let parts: Vec<&str> = e.fix.split('`').collect();
    let (decl, file) = (parts[1], parts[5]);
    assert!(file.starts_with("<!doctype html>"), "{file}");
    let errs = run(&format!("{source}{decl}\n"), Some(file));
    assert!(errs.is_empty(), "{errs:?}");
    // Le gabarit existe déjà : la déclaration seule.
    let errs = run(source, Some(file));
    assert!(
        errs[0]
            .fix
            .starts_with("declare `page \"/login\" () render \"login.html\";`"),
        "{errs:?}"
    );
}
