//! Rapport n° 58 (10 décembre 2026), à la compilation :
//! - G1 : l'action qui reçoit l'`id` d'un `ui="reference <vue>"` relit la
//!   vue pour lui, par un `check exists`, sinon E0524 avec le `check` exact ;
//! - m4 : le libellé de la vue n'est jamais `null` (E0524) ;
//! - m3 : `{{markdown}}` n'a pour parent direct qu'un élément où un bloc va
//!   (liste blanche), et rien sous `<plaintext>`, `<listing>`, `<frameset>`.

use lingot_check::{SourceSet, check};

const TABLES: &str = "
table teams (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table clients (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  team_id id references teams(id) on delete set null,
  name text not null,
  nick text
);
table deals (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  client_id id references clients(id) on delete set null
);
view find_clients(q text = null) as
  select c.id, c.name as label from clients c
  where c.owner = session.user_id and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_clients: authenticated;
view find_in_teams(q text = null) as
  select c.id, c.name as label from clients c join teams t on t.id = c.team_id
  where c.owner = session.user_id and t.name <> 'archive' and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_in_teams: authenticated;
view find_any(q text = null) as
  select c.id, c.name as label from clients c
  where matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_any: public;
view find_nick(q text = null) as
  select c.id, c.nick as label from clients c
  where c.owner = session.user_id and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_nick: authenticated;
view find_nick_or_name(q text = null) as
  select c.id, coalesce(c.nick, c.name) as label from clients c
  where c.owner = session.user_id and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_nick_or_name: authenticated;
view find_with_team(q text = null) as
  select c.id, c.name || ' ' || t.name as label from clients c left join teams t on t.id = c.team_id
  where c.owner = session.user_id and matches(c.name, :q)
  order by rank desc, c.id desc limit 10;
policy find_with_team: authenticated;
view body_of(id id) returns one as
  select c.name from clients c where c.id = :id and c.owner = session.user_id;
policy body_of: authenticated;
";

fn app(actions: &str, page: &str) -> SourceSet {
    let source =
        format!("{TABLES}{actions}\npage \"/\" () load c = body_of(id => 1) render \"p.html\" layout \"base.html\";\n");
    SourceSet {
        toml: Some("name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[ui]\n".into()),
        files: vec![("app.lingot".into(), source)],
        templates: vec![
            (
                "base.html".into(),
                "<!doctype html><html lang=\"en\"><head><title>T</title></head><body>{{> content}}</body></html>"
                    .into(),
            ),
            ("p.html".into(), format!("<h1>Deals</h1>{page}")),
        ],
        ..Default::default()
    }
}

/// (code, message, correction) des erreurs.
fn errors(actions: &str, page: &str) -> Vec<(String, String, String)> {
    let res = check(&app(actions, page));
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

fn field(view: &str) -> String {
    format!(
        "<form lingot-action=\"set_client\"><input type=\"hidden\" name=\"deal\" value=\"1\">\
<label ui=\"label\">Client <select ui=\"reference {view}\" name=\"client_id\" required \
data-reference-labels=\"No match|1 match|# matches|Search failed\"><option value=\"\">Search</option></select></label>\
<button ui=\"button\">Save</button></form>"
    )
}

fn action(params: &str, body: &str, policy: &str) -> String {
    format!(
        "action set_client(deal id, {params}) as\nbegin\n{body}\n  update deals set client_id = :client_id where id = :deal and owner = session.user_id;\nend;\npolicy set_client: {policy};\n"
    )
}

const OWN: &str =
    "  check exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';";

#[test]
fn g1_an_id_from_a_reference_is_checked_against_the_view() {
    // Sans vérification : refusé, avec le `check` exact.
    let e = errors(&action("client_id id", "", "authenticated"), &field("find_clients"));
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "E0524");
    assert!(e[0].1.contains("never checks"), "{e:?}");
    assert!(
        e[0].2.contains(
            "check exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';"
        ),
        "{e:?}"
    );
    // La correction proposée, appliquée telle quelle, passe.
    assert_eq!(
        errors(&action("client_id id", OWN, "authenticated"), &field("find_clients")),
        vec![]
    );
    // Autres alias, terme en plus, égalité inversée : admis.
    let other = "  check :deal > 0 and exists (select 1 from clients x where :client_id = x.id and x.name <> '' and x.owner = session.user_id) else 'not_found';";
    assert_eq!(
        errors(&action("client_id id", other, "authenticated"), &field("find_clients")),
        vec![]
    );
    // Un `exists` qui oublie la portée de la vue : refusé.
    let loose = "  check exists (select 1 from clients c where c.id = :client_id) else 'not_found';";
    let e = errors(&action("client_id id", loose, "authenticated"), &field("find_clients"));
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "E0524");
    // Un `exists` sur l'`id` d'un autre paramètre : refusé.
    let wrong =
        "  check exists (select 1 from clients c where c.id = :deal and c.owner = session.user_id) else 'not_found';";
    assert_eq!(
        errors(&action("client_id id", wrong, "authenticated"), &field("find_clients")).len(),
        1
    );
    // Nié : refusé.
    let negated = "  check not exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';";
    assert_eq!(
        errors(
            &action("client_id id", negated, "authenticated"),
            &field("find_clients")
        )
        .len(),
        1
    );
    // Un `update` borné par le propriétaire ne suffit pas : la preuve est le `check`.
    let e = errors(&action("client_id id", "", "authenticated"), &field("find_clients"));
    assert_eq!(e.len(), 1);
}

#[test]
fn g1_an_optional_id_joins_and_rules() {
    // Paramètre facultatif : la correction propose `:p is null or exists (...)`.
    let e = errors(
        &action("client_id id = null", "", "authenticated"),
        &field("find_clients"),
    );
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].2.contains("(:client_id is null or exists ("), "{e:?}");
    let optional = "  check :client_id is null or exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';";
    assert_eq!(
        errors(
            &action("client_id id = null", optional, "authenticated"),
            &field("find_clients")
        ),
        vec![]
    );
    // Une vue jointe : mêmes tables, même jointure.
    let e = errors(&action("client_id id", OWN, "authenticated"), &field("find_in_teams"));
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].2.contains(
            "exists (select 1 from clients c join teams t on t.id = c.team_id where c.id = :client_id and c.owner = session.user_id and t.name <> 'archive')"
        ),
        "{e:?}"
    );
    let joined = "  check exists (select 1 from clients k join teams m on m.id = k.team_id where k.id = :client_id and m.name <> 'archive' and k.owner = session.user_id) else 'not_found';";
    assert_eq!(
        errors(
            &action("client_id id", joined, "authenticated"),
            &field("find_in_teams")
        ),
        vec![]
    );
    // Une vue `public` sans portée : l'existence suffit.
    let any = "  check exists (select 1 from clients c where c.id = :client_id) else 'not_found';";
    assert_eq!(
        errors(&action("client_id id", any, "authenticated"), &field("find_any")),
        vec![]
    );
    // Une action `public` pour une vue `authenticated` : refusée.
    let e = errors(&action("client_id id", OWN, "public"), &field("find_clients"));
    assert!(e.iter().any(|x| x.0 == "E0524" && x.1.contains("is `public`")), "{e:?}");
}

#[test]
fn m4_the_label_of_a_reference_is_never_null() {
    for view in ["find_nick", "find_with_team"] {
        let e = errors(&action("client_id id", OWN, "authenticated"), &field(view));
        assert_eq!(e.len(), 1, "{view}: {e:?}");
        assert_eq!(e[0].0, "E0524");
        assert!(e[0].1.contains("may be `null`"), "{view}: {e:?}");
        assert!(e[0].2.contains("coalesce("), "{view}: {e:?}");
    }
    assert_eq!(
        errors(
            &action("client_id id", OWN, "authenticated"),
            &field("find_nick_or_name")
        ),
        vec![]
    );
}

#[test]
fn m3_markdown_goes_only_where_a_block_goes() {
    for parent in [
        "output", "progress", "meter", "bdo", "rt", "label", "th", "summary", "dt", "address",
    ] {
        let e = errors("", &format!("<{parent}>{{{{markdown c.name}}}}</{parent}>"));
        assert!(e.iter().any(|x| x.0 == "E0120"), "<{parent}> admitted: {e:?}");
    }
    for deep in ["plaintext", "listing", "frameset"] {
        let e = errors("", &format!("<{deep}><div>{{{{markdown c.name}}}}</div></{deep}>"));
        assert!(e.iter().any(|x| x.0 == "E0120"), "<{deep}> admitted: {e:?}");
    }
    for parent in [
        "div",
        "article",
        "section",
        "main",
        "li",
        "td",
        "dd",
        "blockquote",
        "details",
        "figure",
        "form",
    ] {
        let page = match parent {
            "li" => "<ul><li>{{markdown c.name}}</li></ul>".to_string(),
            "td" => "<table><tbody><tr><td>{{markdown c.name}}</td></tr></tbody></table>".to_string(),
            "dd" => "<dl><dt>Body</dt><dd>{{markdown c.name}}</dd></dl>".to_string(),
            "details" => "<details><summary>More</summary>{{markdown c.name}}</details>".to_string(),
            _ => format!("<{parent}>{{{{markdown c.name}}}}</{parent}>"),
        };
        assert_eq!(errors("", &page), vec![], "{page}");
    }
}
