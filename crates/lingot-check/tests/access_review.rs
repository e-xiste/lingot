//! `lingot access` pour un relecteur : ce qui lie les lignes d'une vue à
//! l'appelant, le corps des prédicats, les routes (pages, formulaires,
//! `expose`, `download`, `schedule`) et les réglages de `lingot.toml` qui
//! s'écartent du défaut.

use lingot_check::ir::Program;
use lingot_check::report::{Route, access, access_json, access_text, routes, settings};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/n.redb\"\n";
const OPERATOR: &str = "[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
enum role ('client', 'staff');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, role role not null, unique (user_id));
table projects (id id primary key, name text not null);
table members (
  id id primary key,
  project_id id not null references projects(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (project_id, user_id)
);
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  project_id id not null references projects(id) on delete cascade,
  title text not null
);
table tickets (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  reviewer id references auth_user(id) on delete cascade,
  parent id references tickets(id) on delete cascade,
  secret text not null
);
table ticket_notes (id id primary key, ticket_id id not null references tickets(id) on delete cascade, body text not null);
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff');
predicate member_of(project_id id) as
  exists (select 1 from members m where m.project_id = :project_id and m.user_id = session.user_id);
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn program(toml: &str, extra: &str, templates: &[(&str, &str)]) -> Program {
    let mut all = vec![("login.html".to_string(), LOGIN.to_string())];
    all.extend(templates.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    let res = check(&SourceSet {
        toml: Some(toml.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{BASE}\npage \"/login\" () render \"login.html\";\n{extra}"),
        )],
        templates: all,
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

fn prog(extra: &str) -> Program {
    program(TOML, extra, &[])
}

/// (genre, égalités retenues, conditions source) de la vue `v`.
fn scope_of(extra: &str) -> (&'static str, Vec<String>, Vec<String>) {
    let p = prog(extra);
    let entry = access(&p).into_iter().find(|e| e.name == "v").unwrap();
    let s = entry.scope.unwrap();
    (s.kind, s.by, s.conds)
}

fn full(extra: &str) -> lingot_check::report::Scope {
    let p = prog(extra);
    access(&p).into_iter().find(|e| e.name == "v").unwrap().scope.unwrap()
}

// Rapport n° 14 du testeur : dix vues que l'outil disait cloisonnées et qui
// rendaient les lignes d'autrui. Aucune ne doit être dite `user`.
#[test]
fn a_view_is_scoped_only_when_no_table_it_renders_escapes_the_user() {
    let traps = [
        // L'égalité porte sur une table jointe qui ne borne pas les lignes rendues.
        (
            "select n.id, n.title from notes n join profiles p on p.user_id = session.user_id where n.project_id = :d order by n.id limit 50",
            "notes",
        ),
        (
            "select n.id, n.title from profiles p join notes n on n.project_id = :d where p.user_id = session.user_id order by n.id limit 50",
            "notes",
        ),
        // La table principale est bornée, les données viennent d'ailleurs.
        (
            "select k.title from notes n join notes k on k.title = n.title where n.owner = session.user_id order by k.id limit 50",
            "notes",
        ),
        (
            "select n.id, array(select k.title from notes k where k.title = n.title order by k.id limit 5) as same from notes n where n.owner = session.user_id order by n.id limit 50",
            "notes",
        ),
        (
            "select n.id, (select count(k.id) from notes k where k.title = n.title) as same from notes n where n.owner = session.user_id order by n.id limit 50",
            "notes",
        ),
    ];
    for (select, free) in traps {
        let s = full(&format!("view v(d id = null) as {select}; policy v: authenticated;"));
        assert_eq!(s.kind, "partial", "{select}");
        assert_eq!(s.free, [free], "{select}");
        let text = access_text(&prog(&format!(
            "view v(d id = null) as {select}; policy v: authenticated;"
        )));
        assert!(text.contains("NOT bounded by user: notes"), "{text}");
    }
    // Un `exists` lié par une colonne ordinaire : conditionnel.
    let s = full(
        "view v() as select n.id from notes n
           where exists (select 1 from notes k where k.title = n.title and k.owner = session.user_id)
           order by n.id limit 50 scan (notes);
         policy v: authenticated;",
    );
    assert_eq!((s.kind, s.by.len()), ("conditional", 0));
    // Une clé et sa référence relient : le parent d'une ligne bornée.
    let s = full(
        "view v() as select n.id, p.name from notes n join projects p on p.id = n.project_id
           where n.owner = session.user_id order by n.id limit 50;
         policy v: authenticated;",
    );
    // ... mais montée vers un parent : dit à part, jamais `user`.
    assert_eq!(
        (s.kind, s.references),
        ("references", vec!["projects (by notes.project_id)".to_string()])
    );
    // On ne repart pas d'un parent : ses autres enfants ne sont pas bornés.
    let s = full(
        "view v() as select n.id, n.title from projects p join members m on m.project_id = p.id
           join notes n on n.project_id = p.id where m.user_id = session.user_id order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(s.kind, "partial", "{s:?}");

    // Rapport n° 15 : seize vues encore dites `user` à tort.
    let lies = [
        // Deux références au même parent ne relient rien.
        "select k.id, k.title from notes n join notes k on k.project_id = n.project_id where n.owner = session.user_id order by k.id limit 50",
        "select k.id, k.title from notes n join projects p on p.id = n.project_id join notes k on k.project_id = p.id where n.owner = session.user_id order by k.id limit 50",
        "select k.id, k.title from notes n join members m on m.project_id = n.project_id join notes k on k.owner = m.user_id where n.owner = session.user_id order by k.id limit 50",
        "select n.id, array(select k.title from notes k where k.project_id = n.project_id order by k.id limit 5) as same from notes n where n.owner = session.user_id order by n.id limit 50",
        // Une colonne qui ne porte pas un compte ne borne pas.
        "select n.id, n.title from notes n where n.project_id = session.user_id order by n.id limit 50",
        "select n.id, n.title from notes n where n.id = session.user_id order by n.id limit 50",
    ];
    for select in lies {
        let s = full(&format!("view v() as {select}; policy v: authenticated;"));
        assert!(matches!(s.kind, "partial" | "conditional"), "{select}\n{s:?}");
    }
    // La présence d'une ligne d'autrui lue par un `exists` est citée.
    let s = full(
        "view v(q text) as select n.id from notes n where n.owner = session.user_id
           and exists (select 1 from notes k where k.project_id = n.project_id and contains(k.title, :q))
           order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(s.filters, ["notes"]);
    // La ligne que choisit un paramètre est nommée, à rapprocher de la règle.
    let s = full(
        "view v(id id, other id) returns one as select n.title from notes n where n.id = :other;
         policy v: exists (select 1 from notes n where n.id = :id and n.owner = session.user_id);",
    );
    assert_eq!((s.kind, s.chosen), ("none", vec!["notes.id = :other".to_string()]));
    assert_eq!(s.unruled, ["other"]);
    // Les enfants directs d'une ligne bornée : `user`.
    let s = full(
        "view v() as select m.id, m.user_id from notes n join projects p on p.id = n.project_id
           join members m on m.project_id = p.id where n.owner = session.user_id order by m.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(s.kind, "partial", "{s:?}");
    let s = full(
        "view v() as select p.role from auth_user u join profiles p on p.user_id = u.id
           where u.id = session.user_id order by p.id limit 5;
         policy v: authenticated;",
    );
    assert_eq!(
        (s.kind, s.children),
        ("user", vec!["profiles (by user_id)".to_string()])
    );
}

#[test]
fn a_view_bounded_by_the_user_says_which_column() {
    let (kind, by, conds) = scope_of(
        "view v() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id page 20;
         policy v: authenticated;",
    );
    assert_eq!(kind, "user");
    assert_eq!(by, ["notes.owner = session.user_id"]);
    assert_eq!(conds, ["n.owner = session.user_id"]);

    // L'égalité peut porter sur une table jointe : elle est nommée.
    let (kind, by, _) = scope_of(
        "view v() as select n.id, n.title from members m join notes n on n.project_id = m.project_id
           where m.user_id = session.user_id order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(kind, "partial");
    assert_eq!(by, ["members.user_id = session.user_id"]);
    // Rapport n° 15 : deux références au même projet ne font pas de la
    // seconde table un enfant de la première. Dit `partial`, la table nommée.
    assert_eq!(
        full(
            "view v() as select n.id, n.title from members m join notes n on n.project_id = m.project_id
           where m.user_id = session.user_id order by n.id limit 50;
         policy v: authenticated;"
        )
        .free,
        ["notes"]
    );

    // La table des comptes : sa clé.
    let (kind, by, _) = scope_of(
        "view v() returns one as select u.email from auth_user u where u.id = session.user_id;
         policy v: authenticated;",
    );
    assert_eq!((kind, by), ("user", vec!["auth_user.id = session.user_id".to_string()]));
}

#[test]
fn an_exists_tied_to_the_row_scopes_and_a_role_does_not() {
    // Le prédicat reçoit une colonne de la ligne : l'`exists` la lit.
    let (kind, by, conds) = scope_of(
        "view v(project_id id) as select n.id, n.title from notes n
           where n.project_id = :project_id and member_of(n.project_id) order by n.id limit 50;
         policy v: authenticated;",
    );
    // Rapport n° 14 du testeur : un `exists`, même lié à la ligne, peut
    // l'être par une colonne qui n'identifie rien. Il n'est jamais annoncé
    // comme un cloisonnement : ses conditions sont citées.
    assert_eq!(kind, "conditional");
    assert!(by.is_empty());
    assert_eq!(conds, ["member_of(n.project_id)"]);

    // Un rôle dans le `where` : `session.user_id` y figure, aucune ligne
    // n'est bornée par lui.
    let (kind, by, conds) = scope_of(
        "view v(project_id id) as select n.id, n.title from notes n
           where n.project_id = :project_id and is_staff() order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(kind, "conditional");
    assert!(by.is_empty());
    assert_eq!(conds, ["is_staff()"]);

    // Un `exists` sur le paramètre, sans lien avec la ligne : pareil.
    let (kind, by, _) = scope_of(
        "view v(project_id id) as select n.id, n.title from notes n
           where n.project_id = :project_id and member_of(:project_id) order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!((kind, by.len()), ("conditional", 0));
}

#[test]
fn a_branch_of_an_or_is_not_a_scope() {
    let extra = "view v(project_id id) as select n.id, n.title from notes n
           where n.project_id = :project_id and (n.owner = session.user_id or is_staff()) order by n.id limit 50;
         policy v: authenticated;";
    let (kind, by, conds) = scope_of(extra);
    assert_eq!(kind, "conditional");
    assert!(by.is_empty());
    assert_eq!(conds, ["(n.owner = session.user_id or is_staff())"]);
    let p = prog(extra);
    assert!(
        access_text(&p)
            .contains("  scope:  not scoped by user in every case: (n.owner = session.user_id or is_staff())\n"),
        "{}",
        access_text(&p)
    );
    assert!(
        access_json(&p).contains(
            "\"scope\":{\"kind\":\"conditional\",\"by\":[],\"children\":[],\"references\":[],\"owned_references\":[],\"free\":[\"notes\"],\"filters\":[],\"chosen\":[\"notes.project_id = :project_id\"],\"unruled\":[\"project_id\"],\"where\":[\"(n.owner = session.user_id or is_staff())\"]}"
        ),
        "{}",
        access_json(&p)
    );
}

#[test]
fn a_left_join_on_the_user_is_not_a_scope() {
    // La condition d'un `left join` ne retire aucune ligne.
    let (kind, by, conds) = scope_of(
        "view v(project_id id) as select n.id, n.title, m.id as member from notes n
           left join members m on m.project_id = n.project_id and m.user_id = session.user_id
           where n.project_id = :project_id order by n.id limit 50;
         policy v: is_staff();",
    );
    // La table jointe est bornée, celle dont viennent les lignes ne l'est pas.
    assert_eq!(kind, "partial");
    assert_eq!(by, ["members.user_id = session.user_id"]);
    assert!(conds.is_empty());
}

#[test]
fn a_view_without_the_user_says_so() {
    let extra = "view v(project_id id) as select n.id, n.title from notes n
           where n.project_id = :project_id order by n.id limit 50;
         policy v: member_of(:project_id);";
    let (kind, by, conds) = scope_of(extra);
    assert_eq!(kind, "none");
    assert!(by.is_empty() && conds.is_empty());
    let p = prog(extra);
    assert!(
        access_text(&p).contains(
            "view v\n  policy: member_of(:project_id)\n  reads:  members, notes\n  scope:  not scoped by user (all rows the rule admits)\n  chosen: notes.project_id = :project_id\n  routes: none (no page, route or download reads it)\n"
        ),
        "{}",
        access_text(&p)
    );
    assert!(
        access_json(&p).contains("\"scope\":{\"kind\":\"none\",\"by\":[],\"children\":[],\"references\":[],\"owned_references\":[],\"free\":[\"notes\"],\"filters\":[],\"chosen\":[\"notes.project_id = :project_id\"],\"unruled\":[],\"where\":[]},\"routes\":[],\"api\":false}"),
        "{}",
        access_json(&p)
    );
    // Une vue bornée : le texte cite l'égalité.
    let p = prog(
        "view v() as select n.id from notes n where n.owner = session.user_id order by n.id page 20;
         policy v: authenticated;",
    );
    assert!(
        access_text(&p).contains("  scope:  notes.owner = session.user_id\n"),
        "{}",
        access_text(&p)
    );
    assert!(
        access_json(&p).contains(
            "\"scope\":{\"kind\":\"user\",\"by\":[\"notes.owner = session.user_id\"],\"children\":[],\"references\":[],\"owned_references\":[],\"free\":[],\"filters\":[],\"chosen\":[],\"unruled\":[],\"where\":[\"n.owner = session.user_id\"]}"
        ),
        "{}",
        access_json(&p)
    );
}

#[test]
fn predicates_are_listed_with_their_body() {
    let p = prog("");
    let text = access_text(&p);
    assert!(
        text.contains(
            "predicates\n  is_staff(): exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff')\n  member_of(project_id id): exists (select 1 from members m where m.project_id = :project_id and m.user_id = session.user_id)\n"
        ),
        "{text}"
    );
    let json = access_json(&p);
    assert!(
        json.contains(
            "{\"name\":\"member_of\",\"kind\":\"predicate\",\"params\":\"project_id id\",\"body\":\"exists (select 1 from members m where m.project_id = :project_id and m.user_id = session.user_id)\"}"
        ),
        "{json}"
    );
    assert_eq!(p.predicates.len(), 2);
}

const ROUTES: &str = "
view mine() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id page 20;
policy mine: authenticated;
view all_notes() as select n.id, n.title from notes n order by n.id page 20 scan (notes);
policy all_notes: is_staff();
view note(id id) returns one as select n.id, n.title from notes n where n.id = :id and n.owner = session.user_id;
policy note: authenticated;
view hidden() as select p.id from projects p order by p.id limit 5 scan (projects);
policy hidden: public;

action add_note(project_id id, title text) as
begin
  insert into notes (project_id, title) values (:project_id, :title);
end;
policy add_note: member_of(:project_id);
action rename(id id, title text) as
begin
  update notes set title = :title where id = :id and owner = session.user_id;
end;
policy rename: authenticated;
action purge() as
begin
  delete from notes where title = '';
end;
policy purge: operator;

page \"/\" () load mine = mine() render \"home.html\";
page \"/notes/{id}\" (id id) load n = note(id => :id) render \"note.html\";
page \"/about\" () render \"about.html\";
expose view all_notes or mine as get \"/api/notes\";
expose action rename as put \"/api/notes/{id}\" returns note(id => id);
expose action purge as post \"/_ops/purge\";
schedule purge every interval '5 minutes';
";

const HOME: &str = "{{#each mine.rows as n}}<p>{{n.title}}</p>{{/each}}
<form lingot-action=\"add_note\"><input name=\"project_id\"><input name=\"title\"></form>
{{#if session.user_id}}<form lingot-action=\"auth_logout\"><button>bye</button></form>{{/if}}";

fn routed() -> Program {
    program(
        &format!("{TOML}{OPERATOR}"),
        ROUTES,
        &[
            ("home.html", HOME),
            ("note.html", "<p>{{n.title}}</p>"),
            ("about.html", "<p>about</p>"),
        ],
    )
}

fn route<'a>(all: &'a [Route], name: &str) -> &'a Route {
    all.iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("no route {name}"))
}

#[test]
fn routes_list_every_door_with_its_rule() {
    let p = routed();
    let all = routes(&p);
    let line = |name: &str| {
        let r = route(&all, name);
        let targets: Vec<String> = r
            .targets
            .iter()
            .map(|t| format!("{} {} [{}] {}", t.kind, t.name, t.policy, t.role))
            .collect();
        format!("{} | {} | {}", r.via, r.policy, targets.join(" ; "))
    };
    // Pages : `authenticated` dès qu'un `load` n'a aucune vue `public`.
    assert_eq!(line("get /login"), "page | public | ");
    assert_eq!(line("get /about"), "page | public | ");
    assert_eq!(
        line("get /"),
        "page | authenticated | view mine [authenticated] load mine"
    );
    assert_eq!(
        line("get /notes/{id}"),
        "page | authenticated | view note [authenticated] load n"
    );
    // `expose` : vue, `or`, action et sa réponse, unité `operator`.
    assert_eq!(
        line("get /api/notes"),
        "expose | first of: is_staff(); authenticated | view all_notes [is_staff()]  ; view mine [authenticated] alternative"
    );
    assert_eq!(
        line("put /api/notes/{id}"),
        "expose | authenticated | action rename [authenticated]  ; view note [authenticated] response"
    );
    assert_eq!(line("post /_ops/purge"), "expose | operator | action purge [operator] ");
    // Formulaires : seules les actions qu'un gabarit poste.
    assert_eq!(
        line("post /_action/add_note"),
        "form | member_of(:project_id) | action add_note [member_of(:project_id)] "
    );
    let forms: Vec<String> = all.iter().filter(|r| r.via == "form").map(|r| r.path.clone()).collect();
    assert_eq!(
        forms,
        ["/_action/auth_login", "/_action/auth_logout", "/_action/add_note"]
    );
    // Travail planifié : pas de méthode, sa période pour chemin.
    assert_eq!(
        line("every 5 minutes"),
        "schedule | operator | action purge [operator] "
    );
    assert_eq!(line("get /_lingot/health"), "health | public | ");
    assert!(all.iter().all(|r| r.via != "static"));

    let text = access_text(&p);
    for wanted in [
        "  GET    /                     page      authenticated; loads mine [authenticated]\n",
        "  GET    /notes/{id}           page      authenticated; loads n = note [authenticated]\n",
        "  GET    /about                page      public, no load\n",
        "  GET    /api/notes            expose    view all_notes [is_staff()] or mine [authenticated]\n",
        "  PUT    /api/notes/{id}       expose    action rename [authenticated], returns view note [authenticated]\n",
        "  POST   /_action/add_note     form      action add_note [member_of(:project_id)]\n",
        "         every 5 minutes       schedule  action purge [operator]\n",
    ] {
        assert!(text.contains(wanted), "{wanted}\n{text}");
    }
    let json = access_json(&p);
    assert!(
        json.contains(
            "{\"name\":\"put /api/notes/{id}\",\"kind\":\"route\",\"via\":\"expose\",\"method\":\"put\",\"path\":\"/api/notes/{id}\",\"policy\":\"authenticated\",\"targets\":[{\"kind\":\"action\",\"name\":\"rename\",\"policy\":\"authenticated\"},{\"kind\":\"view\",\"name\":\"note\",\"policy\":\"authenticated\",\"role\":\"response\"}]}"
        ),
        "{json}"
    );
    assert!(
        json.contains("{\"name\":\"every 5 minutes\",\"kind\":\"route\",\"via\":\"schedule\",\"method\":\"\",\"path\":\"every 5 minutes\",\"policy\":\"operator\",\"targets\":[{\"kind\":\"action\",\"name\":\"purge\",\"policy\":\"operator\"}]}"),
        "{json}"
    );
}

#[test]
fn each_unit_says_how_it_is_reached() {
    let p = routed();
    let entries = access(&p);
    let reach = |n: &str| {
        let e = entries.iter().find(|e| e.name == n).unwrap();
        (e.routes.join(", "), e.form, e.api)
    };
    // Vues.
    assert_eq!(reach("mine"), ("page /, api get /api/notes".to_string(), false, true));
    assert_eq!(
        reach("note"),
        (
            "page /notes/{id}, response of put /api/notes/{id}".to_string(),
            false,
            false
        )
    );
    assert_eq!(reach("hidden"), (String::new(), false, false));
    // Actions : formulaire, API, les deux, aucune.
    assert_eq!(
        reach("add_note"),
        ("form post /_action/add_note".to_string(), true, false)
    );
    assert_eq!(reach("rename"), ("api put /api/notes/{id}".to_string(), false, true));
    assert_eq!(
        reach("purge"),
        (
            "api post /_ops/purge, schedule every 5 minutes".to_string(),
            false,
            true
        )
    );
    // Actions intégrées : ouvertes seulement si un gabarit les poste.
    assert_eq!(
        reach("auth_login"),
        ("form post /_action/auth_login".to_string(), true, false)
    );
    assert_eq!(
        reach("auth_logout"),
        ("form post /_action/auth_logout".to_string(), true, false)
    );
    assert_eq!(reach("auth_signup"), (String::new(), false, false));
    assert_eq!(reach("auth_create_token"), (String::new(), false, false));
    assert_eq!(reach("clock_set"), (String::new(), false, false));
    // Le même calcul que le routeur : `Program::form_routes`.
    let posted: Vec<&str> = p
        .form_routes()
        .iter()
        .zip(&p.actions)
        .filter(|x| *x.0)
        .map(|x| x.1.name.as_str())
        .collect();
    assert_eq!(posted, ["auth_login", "auth_logout", "add_note"]);

    let text = access_text(&p);
    assert!(
        text.contains("action auth_signup\n  policy: public\n  writes: auth_user\n  routes: none (no template posts it, no route exposes it)\n"),
        "{text}"
    );
    assert!(
        text.contains("action auth_logout\n  policy: public\n  routes: form post /_action/auth_logout\n"),
        "{text}"
    );
    assert!(
        text.contains("  routes: api post /_ops/purge, schedule every 5 minutes\n"),
        "{text}"
    );
    let json = access_json(&p);
    assert!(
        json.contains("{\"name\":\"auth_signup\",\"kind\":\"action\",\"policy\":\"public\",\"reads\":[],\"writes\":[\"auth_user\"],\"routes\":[],\"form\":false,\"api\":false}"),
        "{json}"
    );
    assert!(
        json.contains("\"routes\":[\"api put /api/notes/{id}\"],\"form\":false,\"api\":true}"),
        "{json}"
    );
}

#[test]
fn a_view_loaded_by_many_pages_counts_them() {
    let p = program(
        TOML,
        "view me() returns one as select u.email from auth_user u where u.id = session.user_id;
         policy me: public;
         page \"/a\" () load me = me() render \"x.html\";
         page \"/b\" () load me = me() render \"x.html\";
         page \"/c\" () load me = me() render \"x.html\";
         page \"/d\" () load me = me() render \"x.html\";
         expose view me as get \"/api/me\";",
        &[("x.html", "<p>{{me.email}}</p>")],
    );
    let entry = access(&p).into_iter().find(|e| e.name == "me").unwrap();
    assert_eq!(
        entry.routes,
        ["page /a", "page /b", "page /c", "page /d", "api get /api/me"]
    );
    let text = access_text(&p);
    assert!(text.contains("  routes: 4 pages, api get /api/me\n"), "{text}");
    // Une page dont tous les `load` ont une vue `public` reste `public`.
    assert!(text.contains("page      public; loads me [public]\n"), "{text}");
}

#[test]
fn settings_away_from_their_default_are_listed() {
    // Aux défauts : rien, et le texte le dit.
    let plain = prog("");
    assert!(settings(&plain).is_empty());
    assert!(
        access_text(&plain).ends_with("settings: the security settings of lingot.toml are at their defaults\n"),
        "{}",
        access_text(&plain)
    );
    assert!(!access_json(&plain).contains("\"kind\":\"setting\""));

    let toml = "name = \"notes\"\n[server]\nport = 8080\nmax_rows_read = 2000000\nproxies = 1\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 6\nlogin_attempts_per_minute = 1000\n[data]\npath = \"data/n.redb\"\n[uploads]\nmax_file_bytes = 4194304\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";
    let p = program(toml, "", &[]);
    let got: Vec<(&str, String, String)> = settings(&p).into_iter().map(|s| (s.name, s.value, s.default)).collect();
    let want = [
        ("[server] max_rows_read", "2000000", "200000"),
        ("[server] proxies", "1", "0"),
        ("[auth] login_attempts_per_minute", "1000", "10"),
        ("[auth] password_min_length", "6", "8"),
        ("[uploads] max_file_bytes", "4194304", "2097152"),
        ("[operator]", "{\"header\":\"x-ops\",\"token_env\":\"OPS\"}", "null"),
    ];
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0, g.1.as_str(), g.2.as_str()), w);
    }
    let text = access_text(&p);
    assert!(
        text.ends_with(
            "settings (lingot.toml, security settings away from their default)\n  [server] max_rows_read = 2000000 (default 200000)\n  [server] proxies = 1 (default 0)\n  [auth] login_attempts_per_minute = 1000 (default 10)\n  [auth] password_min_length = 6 (default 8)\n  [uploads] max_file_bytes = 4194304 (default 2097152)\n  [operator] header = x-ops, token_env = OPS (default: no operator access)\n"
        ),
        "{text}"
    );
    let json = access_json(&p);
    assert!(
        json.contains(
            "{\"name\":\"[server] max_rows_read\",\"kind\":\"setting\",\"value\":2000000,\"default\":200000}"
        ),
        "{json}"
    );
    assert!(
        json.ends_with("{\"name\":\"[operator]\",\"kind\":\"setting\",\"value\":{\"header\":\"x-ops\",\"token_env\":\"OPS\"},\"default\":null}]"),
        "{json}"
    );
    // Une valeur écrite mais égale au défaut n'est pas un écart.
    let same = program(&format!("{TOML}[uploads]\nmax_file_bytes = 2097152\n"), "", &[]);
    assert!(settings(&same).is_empty());
}

#[test]
fn the_report_keeps_views_and_actions_first() {
    // Les entrées de vues et d'actions gardent leur place et leurs clés ;
    // prédicats, routes et réglages les suivent.
    let p = routed();
    let json = access_json(&p);
    let kinds: Vec<&str> = json
        .split("\"kind\":\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .filter(|k| ["view", "action", "predicate", "route", "setting"].contains(k))
        .collect();
    let first = |k: &str| kinds.iter().position(|x| *x == k).unwrap();
    assert!(json.starts_with(
        "[{\"name\":\"mine\",\"kind\":\"view\",\"policy\":\"authenticated\",\"reads\":[\"notes\"],\"writes\":[],"
    ));
    assert!(
        first("view") < first("predicate") && first("predicate") < first("route") && first("route") < first("setting")
    );
    assert_eq!(access(&p).len(), p.views.len() + p.actions.len());
}

// Rapport n° 16 du testeur : la ligne enfant d'une ligne bornée peut
// appartenir à un autre compte.
#[test]
fn a_child_that_carries_its_own_account_is_not_bounded_by_its_parent() {
    let lies = [
        "select k.id, k.secret from tickets i join tickets k on k.parent = i.id where i.owner = session.user_id order by k.id limit 50",
        "select i.id, array(select k.secret from tickets k where k.parent = i.id order by k.id limit 5) as kids from tickets i where i.owner = session.user_id order by i.id limit 50",
        "select n.body from tickets i join tickets k on k.parent = i.id join ticket_notes n on n.ticket_id = k.id where i.owner = session.user_id order by n.id limit 50",
    ];
    for select in lies {
        let s = full(&format!("view v() as {select}; policy v: authenticated;"));
        assert_eq!(s.kind, "partial", "{select}\n{s:?}");
        assert!(
            s.free
                .contains(&"tickets (child rows carry their own owner)".to_string()),
            "{select}\n{s:?}"
        );
    }
    // Un enfant sans compte propre : borné, et nommé avec sa colonne.
    let s = full(
        "view v() as select n.body from tickets i join ticket_notes n on n.ticket_id = i.id
           where i.owner = session.user_id order by n.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(
        (s.kind, s.children),
        ("user", vec!["ticket_notes (by ticket_id)".to_string()])
    );
    // Le parent d'une ligne bornée, quand il porte un compte : jamais rassurant.
    let s = full(
        "view v() as select k.secret from tickets i join tickets k on k.id = i.parent
           where i.owner = session.user_id order by i.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(s.kind, "partial", "{s:?}");
    assert_eq!(s.owned_refs, ["tickets (by tickets.parent; has its own owner)"]);
    // La borne passe par le compte : la colonne suivie est nommée.
    let s = full(
        "view v() as select k.secret from auth_user u join tickets k on k.reviewer = u.id
           where u.id = session.user_id order by k.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!(
        (s.kind, s.children),
        ("user", vec!["tickets (by reviewer)".to_string()])
    );
    // Deux colonnes de compte égales, dont celle qui borne : borné.
    let s = full(
        "view v() as select i.secret, p.role from tickets i join profiles p on p.user_id = i.owner
           where p.user_id = session.user_id order by i.id limit 50;
         policy v: authenticated;",
    );
    assert_eq!((s.kind, s.children), ("user", vec!["tickets (by owner)".to_string()]));
}
