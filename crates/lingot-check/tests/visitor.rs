//! Issue #5 : `session.visitor` dans les règles, les vues et les actions.
use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"visits\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/v.redb\"\n";

const BASE: &str = "
table proposals (
  id      id primary key,
  visitor text not null default session.visitor,
  tag     text,
  title   text not null
);
view mine() as
  select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 50;
policy mine: public;
action propose(title text) as begin
  insert into proposals (title) values (:title);
end;
policy propose: public;
action withdraw(id id) as begin
  delete from proposals where id = :id;
end;
policy withdraw: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);
page \"/login\" () render \"login.html\";
";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![
            ("login.html".into(), "<h1>In</h1>".into()),
            (
                "home.html".into(),
                "<ul>{{#each mine.rows as p}}<li>{{p.title}}</li>{{/each}}</ul>".into(),
            ),
        ],
        ..Default::default()
    }
}

#[test]
fn a_browser_owns_its_rows_and_its_rule_admits_visitors_without_an_account() {
    let res = check(&app("page \"/\" () load mine = mine() render \"home.html\";"));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert!(p.uses_visitor);
    let withdraw = p.actions.iter().find(|a| a.name == "withdraw").unwrap();
    assert!(withdraw.policy.admits_anonymous());
    // La page n'exige pas de compte ; aucune note d'un `or` fermé.
    assert!(!p.page_session(&p.pages[1]), "{:?}", p.pages[1].path);
}

#[test]
fn the_column_of_the_browser_receives_only_session_visitor() {
    for extra in [
        "action forge(v text, title text) as begin insert into proposals (visitor, title) values (:v, :title); end;\npolicy forge: public;",
        "action steal(id id, v text) as begin update proposals set visitor = :v where id = :id; end;\npolicy steal: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);",
    ] {
        let res = check(&app(extra));
        let e = res
            .errors
            .iter()
            .find(|e| e.code == "E0305")
            .unwrap_or_else(|| panic!("{extra}: {:#?}", res.errors));
        assert!(e.message.contains("defaults to `session.visitor`"), "{e:?}");
        assert!(e.fix.contains("write `session.visitor`"), "{e:?}");
    }
    // Écrire `session.visitor` lui-même reste admis (dans une colonne qui
    // admet `null` : un appel d'API par jeton n'a pas de navigateur).
    let res = check(&app(
        "table notes (id id primary key, visitor text default session.visitor, body text not null);\naction again(body text) as begin insert into notes (visitor, body) values (session.visitor, :body); end;\npolicy again: public;",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn a_rule_on_a_column_anyone_writes_proves_nothing() {
    // `tag` reçoit ce que l'appelant envoie : une règle `tag = session.visitor`
    // ne lie pas la ligne au navigateur.
    let res = check(&app(
        "action retag(id id, t text) as begin update proposals set tag = :t where id = :id; end;\npolicy retag: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);\naction drop_tagged(id id) as begin delete from proposals where id = :id; end;\npolicy drop_tagged: exists (select 1 from proposals p where p.id = :id and p.tag = session.visitor);",
    ));
    assert!(res.errors.iter().any(|e| e.code == "E0305"), "{:#?}", res.errors);
}

#[test]
fn session_visitor_is_a_text_default_and_never_reaches_a_cached_page() {
    let res = check(&app(
        "table counts (id id primary key, who id default session.visitor);",
    ));
    assert!(
        res.errors
            .iter()
            .any(|e| e.code == "E0215" && e.message.contains("`text` columns only")),
        "{:#?}",
        res.errors
    );
    let res = check(&app(
        "page \"/\" () load mine = mine() cache interval '1 minute' render \"home.html\";",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0523")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("session.visitor"), "{e:?}");
    // Une autre valeur de session : la correction nomme les deux.
    let res = check(&app(
        "view who() returns one as select session.browser as b;\npolicy who: public;",
    ));
    assert!(
        res.errors.iter().any(|e| e.fix.contains("session.visitor")),
        "{:#?}",
        res.errors
    );
    // Un `load` ne passe pas le navigateur : la vue le lit elle-même.
    let res = check(&app(
        "view theirs(v text) as select p.id, p.title from proposals p where p.visitor = :v order by p.id limit 50;\npolicy theirs: public;\npage \"/\" () load mine = theirs(v => session.visitor) render \"home.html\";",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0212")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    // Rapport n° 82, m4 : la correction mène à une source qui compile.
    assert!(e.fix.contains("write `session.visitor` where it reads `:v`"), "{e:?}");
}

/// Rapport n° 82, M4, m5, m6 : les corrections proposées pour une table
/// d'un navigateur ne ramènent pas aux comptes, et compilent.
#[test]
fn the_fixes_for_a_browser_table_stay_with_the_browser() {
    let res = check(&app(
        "action ren(id id, t text) as begin update proposals set title = :t where id = :id; end;\npolicy ren: public;",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0305")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(
        e.fix.contains(
            "policy ren: exists (select 1 from proposals x where x.id = :id and x.visitor = session.visitor);"
        ),
        "{e:?}"
    );
    assert!(!e.fix.contains("<members>"), "{e:?}");
    // La forme proposée compile.
    let res = check(&app(
        "action ren(id id, t text) as begin update proposals set title = :t where id = :id; end;\npolicy ren: exists (select 1 from proposals x where x.id = :id and x.visitor = session.visitor);",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);

    // Upsert : la clé du navigateur.
    let res = check(&app(
        "table carts (id id primary key, visitor text not null default session.visitor, item text not null, qty int not null, unique (item));\naction add(item text) as begin insert into carts (item, qty) values (:item, 1) on conflict (item) do update set qty = carts.qty + 1; end;\npolicy add: public;",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0305")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("declare `unique (visitor, item)`"), "{e:?}");

    // m5 : `session.visitor` écrit dans une colonne `not null`.
    let res = check(&app(
        "action again(title text) as begin insert into proposals (visitor, title) values (session.visitor, :title); end;\npolicy again: public;",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0205")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(
        e.fix.contains("leave `visitor` out of the `insert`") && !e.fix.contains("coalesce"),
        "{e:?}"
    );

    // m6 : un `or` de règles sur le navigateur refuse un navigateur neuf.
    let res = check(&app(
        "view byvisitor() as select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 5;\npolicy byvisitor: exists (select 1 from proposals x where x.visitor = session.visitor);\nview other() as select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 5;\npolicy other: exists (select 1 from proposals x where x.visitor = session.visitor and x.tag is null);\npage \"/\" () load mine = byvisitor() or other() render \"home.html\";",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let notes = res.program.unwrap().role_notes.join("\n");
    assert!(
        notes.contains(
            "a rule written as a condition on `session.visitor`, which refuses a new browser: it has no row yet"
        ) && !notes.contains("session.user_id"),
        "{notes}"
    );
}

/// Issue #35 : une action exposée qui remplit la colonne `not null` du
/// navigateur est notée, et son code est `no_browser`.
#[test]
fn an_exposed_write_without_a_browser_is_noted() {
    let res = check(&app("expose action propose as post \"/api/propose\";"));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "propose").unwrap();
    assert!(a.error_codes.iter().any(|c| c == "no_browser"), "{:?}", a.error_codes);
    let notes = p.role_notes.join("\n");
    assert!(notes.contains("the call always fails with `no_browser`"), "{notes}");
}

/// Rapport n° 83, M3 : « scoped by browser » seulement pour une égalité sur
/// la colonne du navigateur.
#[test]
fn access_says_scoped_by_browser_only_for_the_column_of_the_browser() {
    let res = check(&app(
        "view leaky(t text = null) as select p.id, p.title from proposals p where p.visitor = session.visitor or p.title = :t order by p.id limit 5 scan (proposals);\npolicy leaky: public;\nview tagged() as select p.id, p.title from proposals p where p.tag = session.visitor order by p.id limit 5;\npolicy tagged: public;\nview nul() as select p.id, p.title from proposals p where session.visitor is not null order by p.id limit 5 scan (proposals);\npolicy nul: public;\npage \"/\" () load mine = mine() render \"home.html\";\npage \"/l\" () load mine = leaky() render \"home.html\";\npage \"/t\" () load mine = tagged() render \"home.html\";\npage \"/n\" () load mine = nul() render \"home.html\";",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let text = lingot_check::report::access_text(&res.program.unwrap());
    let scope_of = |v: &str| {
        let at = text.find(&format!("view {v}\n")).unwrap_or_else(|| panic!("{text}"));
        text[at..]
            .lines()
            .find(|l| l.trim_start().starts_with("scope:"))
            .unwrap()
            .to_string()
    };
    assert!(scope_of("mine").contains("scoped by browser"), "{text}");
    for v in ["leaky", "tagged", "nul"] {
        assert!(!scope_of(v).contains("scoped by browser"), "{v}: {}", scope_of(v));
    }
}

/// Issue #34 : la note d'un `or` fermé vaut pour `download` et `expose`.
#[test]
fn a_closed_or_is_noted_for_a_download_and_an_exposed_view() {
    let views = "table owned (id id primary key, owner id not null, title text not null);\nview byowner() as select o.id, o.title from owned o where o.owner = session.user_id order by o.id limit 50;\npolicy byowner: exists (select 1 from owned o where o.owner = session.user_id);\nview byvisitor() as select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 50;\npolicy byvisitor: exists (select 1 from proposals p where p.visitor = session.visitor);\n";
    let notes = |extra: &str| {
        let res = check(&app(&format!("{views}{extra}")));
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        res.program.unwrap().role_notes.join("\n")
    };
    let dl = notes("download \"/mine.csv\" () from byvisitor() or byowner() as csv;");
    assert!(
        dl.contains("download \"/mine.csv\" reads `byvisitor` or `byowner`: each of these views has a rule written as a condition: one on `session.user_id`")
            && dl.contains("or by one route per view"),
        "{dl}"
    );
    let api = notes("expose view byowner or byvisitor as get \"/api/mine\";");
    assert!(
        api.contains("exposed path \"/api/mine\" reads `byowner` or `byvisitor`")
            && api.contains("`session.visitor` is null under `/api/`")
            && api.contains("end the `or` with one `public` view"),
        "{api}"
    );
    // Une vue `public` en fin d'`or` : plus de note.
    let open = notes(
        "download \"/mine.csv\" () from byvisitor() or mine() as csv;\nexpose view byowner or mine as get \"/api/mine\";",
    );
    assert!(!open.contains("each of these views"), "{open}");
}

/// Issue #11 : `else not_found` suit une condition, et seulement elle.
#[test]
fn else_not_found_follows_a_condition_only() {
    let rule = "exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor)";
    let res = check(&app(&format!(
        "view one(id id) returns one as select p.id, p.title from proposals p where p.id = :id;\npolicy one: {rule} else not_found limit 10 per interval '1 minute';"
    )));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let one = &p.views[p.view("one").unwrap()];
    assert!(
        one.not_found && one.policy_text.ends_with(" else not_found"),
        "{}",
        one.policy_text
    );
    assert!(!p.actions.iter().find(|a| a.name == "withdraw").unwrap().not_found);
    for (policy, fix) in [
        ("public else not_found", "only a condition refuses"),
        (&format!("{rule} else forbidden") as &str, "expected `not_found`"),
    ] {
        let res = check(&app(&format!(
            "view one(id id) returns one as select p.id, p.title from proposals p where p.id = :id;\npolicy one: {policy};"
        )));
        let e = res
            .errors
            .iter()
            .find(|e| e.code == "E0101")
            .unwrap_or_else(|| panic!("{:#?}", res.errors));
        assert!(e.message.contains(fix), "{e:?}");
    }
}

/// Issue #11 : `= absent` se déclare sur un paramètre d'action, et
/// `is absent` ne teste que lui.
#[test]
fn absent_belongs_to_an_action_parameter() {
    let ok = check(&app(
        "action retitle(id id, title text = absent) as begin\n  check :title is not absent else 'nothing_to_change';\n  update proposals set title = :title where id = :id;\nend;\npolicy retitle: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);\nexpose action retitle as patch \"/api/proposals/{id}\";",
    ));
    assert!(ok.errors.is_empty(), "{:#?}", ok.errors);
    let p = ok.program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "retitle").unwrap();
    assert_eq!(a.absent, [1]);
    for (src, code, says) in [
        (
            "view v(t text = absent) as select p.id from proposals p where p.title = :t order by p.id limit 5;\npolicy v: public;",
            "E0215",
            "outside an action",
        ),
        (
            "action a(id id, t text = null) as begin check :t is not absent else 'x'; delete from proposals where id = :id; end;\npolicy a: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);",
            "E0203",
            "declared `= absent`",
        ),
        // Rapport n° 84, m7 et m12.
        (
            "predicate p(id id, q text = absent) as exists (select 1 from proposals x where x.id = :id);",
            "E0215",
            "has no default",
        ),
        (
            "view v() as select p.id from proposals p where contains_all(p.title, 'a b c d e f g h i j k l m n o p q') order by p.id limit 5 scan (proposals);\npolicy v: public;",
            "E0110",
            "at most 16 words",
        ),
    ] {
        let res = check(&app(src));
        let e = res
            .errors
            .iter()
            .find(|e| e.code == code)
            .unwrap_or_else(|| panic!("{:#?}", res.errors));
        assert!(e.message.contains(says), "{e:?}");
    }
}
