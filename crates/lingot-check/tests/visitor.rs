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
    assert!(e.fix.contains("reads `session.visitor` itself"), "{e:?}");
}
