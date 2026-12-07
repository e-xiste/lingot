//! Direct : les tables dont dépend le rendu d'une page (`report::page_reads`).
//! Une page en direct n'est prévenue que des écritures dans ces tables : une
//! table qui manque ici est une page qui garde un contenu périmé.

use lingot_check::ir::Program;
use lingot_check::report::{access, page_reads, view_reads};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"live\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/live.redb\"\n";

const SOURCE: &str = "
enum role ('client', 'staff');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, role role not null, unique (user_id));
table services (id id primary key, name text not null);
table bookings (
  id id primary key,
  client_id id not null references auth_user(id) on delete cascade,
  service_id id not null references services(id) on delete cascade,
  start timestamp not null
);
table notes (id id primary key, service_id id not null references services(id) on delete cascade, body text not null);
table banners (id id primary key, body text not null);
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff');
predicate is_client() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');
predicate has_notes(service_id id) as exists (select 1 from notes n where n.service_id = :service_id);

view services_list() as select s.id, s.name from services s order by s.id limit 50 scan (services);
policy services_list: public;
page \"/plain\" () load l = services_list() render \"list.html\";

view banner() returns one as select b.body from banners b where b.id = 1;
policy banner: public;
layout \"base.html\" load top = banner();
page \"/framed\" () load l = services_list() render \"list.html\" layout \"base.html\";

view staff_services() as select s.id, s.name from services s order by s.id limit 50 scan (services);
policy staff_services: is_staff();
page \"/staff\" () load l = staff_services() render \"list.html\";

view noted() as select s.id, s.name from services s where has_notes(s.id) order by s.id limit 50 scan (services);
policy noted: public;
page \"/noted\" () load l = noted() render \"list.html\";

view busy() as
  select s.id, s.name, (select count(*) from bookings b where b.service_id = s.id) as n
  from services s order by s.id limit 50 scan (services);
policy busy: public;
page \"/busy\" () load l = busy() render \"list.html\";

view with_notes() as
  select s.id, s.name, array(select n.body from notes n where n.service_id = s.id order by n.id limit 5) as notes
  from services s order by s.id limit 50 scan (services);
policy with_notes: public;
page \"/with-notes\" () load l = with_notes() render \"list.html\";

view all_bookings() as select b.id, b.start as name from bookings b order by b.id limit 50 scan (bookings);
policy all_bookings: is_staff();
view my_bookings() as select b.id, b.start as name from bookings b where b.client_id = session.user_id order by b.id limit 50;
policy my_bookings: is_client();
page \"/bookings\" () load l = all_bookings() or my_bookings() render \"list.html\";

view own() as select b.id, b.start as name from bookings b where b.client_id = session.user_id order by b.id limit 50;
policy own: public;
page \"/own\" () load l = own() render \"list.html\";

view of_client(client id) as select b.id, b.start as name from bookings b where b.client_id = :client order by b.id limit 50;
policy of_client: public;
page \"/of-me\" () load l = of_client(client => session.user_id) render \"list.html\";

view account() returns one as select u.email as name from auth_user u where u.id = session.user_id;
policy account: authenticated;
page \"/account\" () load a = account() render \"static.html\";

predicate is_early() as exists (select 1 from auth_user u where u.id = session.user_id and u.id < 100);
view early_services() as select s.id, s.name from services s order by s.id limit 50 scan (services);
policy early_services: is_early();
page \"/early\" () load l = early_services() render \"list.html\";

page \"/two\" () load l = services_list() load m = noted() render \"two.html\";
page \"/private\" () authenticated render \"static.html\";
page \"/hello\" () render \"hello.html\";
page \"/login\" () render \"static.html\";
";

const TEMPLATES: [(&str, &str); 5] = [
    ("base.html", "<header>{{top.body}}</header>{{> content}}"),
    (
        "list.html",
        "<ul lingot-live>{{#each l.rows as x}}<li>{{x.name}}</li>{{/each}}</ul>",
    ),
    (
        "two.html",
        "<ul lingot-live>{{#each l.rows as x}}<li>{{x.name}}</li>{{/each}}{{#each m.rows as x}}<li>{{x.name}}</li>{{/each}}</ul>",
    ),
    ("static.html", "<p>ok</p>"),
    (
        "hello.html",
        "<p lingot-live>{{#if session.user_id}}in{{else}}out{{/if}}</p>",
    ),
];

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.to_string())],
        templates: TEMPLATES.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

/// Les tables de la page servie à `path`, par leur nom, triées.
fn reads(p: &Program, path: &str) -> Vec<String> {
    let page = p
        .pages
        .iter()
        .find(|g| g.path == path)
        .unwrap_or_else(|| panic!("no page {path}"));
    let mut names: Vec<String> = page_reads(p, page)
        .into_iter()
        .map(|t| p.schema.tables[t].name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn a_page_reads_the_tables_of_its_loads() {
    let p = program();
    assert!(p.live);
    assert_eq!(reads(&p, "/plain"), ["services"]);
    // Deux `load` : l'union.
    assert_eq!(reads(&p, "/two"), ["notes", "services"]);
    // Aucun `load`, rien qui dépende de l'appelant : aucune table.
    assert_eq!(reads(&p, "/login"), [] as [&str; 0]);
}

#[test]
fn the_loads_of_the_layout_count() {
    let p = program();
    assert_eq!(reads(&p, "/framed"), ["banners", "services"]);
}

#[test]
fn the_access_rule_counts_even_when_the_query_does_not_read_its_table() {
    let p = program();
    // La requête ne lit que `services` ; la règle lit `profiles`. Un droit
    // retiré doit faire relire la page.
    assert_eq!(reads(&p, "/staff"), ["profiles", "services"]);
}

#[test]
fn a_predicate_called_in_a_where_counts() {
    let p = program();
    assert_eq!(reads(&p, "/noted"), ["notes", "services"]);
}

#[test]
fn subqueries_count() {
    let p = program();
    assert_eq!(reads(&p, "/busy"), ["bookings", "services"]);
    assert_eq!(reads(&p, "/with-notes"), ["notes", "services"]);
}

#[test]
fn every_view_of_an_or_counts_with_its_rule() {
    let p = program();
    assert_eq!(reads(&p, "/bookings"), ["bookings", "profiles"]);
}

/// Dépendre de l'appelant n'est pas lire les comptes : sans cela, toute
/// inscription ferait relire toutes les pages de compte (rapport n° 24).
#[test]
fn a_page_that_depends_on_the_caller_does_not_read_the_accounts() {
    let p = program();
    // `session.user_id` dans une vue `public`.
    assert_eq!(reads(&p, "/own"), ["bookings"]);
    // `session.user_id` en argument d'un `load`.
    assert_eq!(reads(&p, "/of-me"), ["bookings"]);
    // Page `authenticated` sans `load`.
    assert_eq!(reads(&p, "/private"), [] as [&str; 0]);
    // `session.user_id` dans le gabarit seulement.
    assert_eq!(reads(&p, "/hello"), [] as [&str; 0]);
}

/// `auth_user` compte comme toute table : pour la page dont une vue, une
/// règle ou un prédicat la lit.
#[test]
fn a_page_reads_the_accounts_when_a_view_or_a_rule_really_does() {
    let p = program();
    // La requête de la vue.
    assert_eq!(reads(&p, "/account"), ["auth_user"]);
    // La règle d'accès, par un prédicat.
    assert_eq!(reads(&p, "/early"), ["auth_user", "services"]);
}

/// Le calcul est celui de `lingot access` : les tables d'une page sont
/// exactement l'union des `reads` de ses vues.
#[test]
fn the_tables_are_those_of_lingot_access() {
    let p = program();
    let entries = access(&p);
    for page in &p.pages {
        let mut expected: Vec<String> = Vec::new();
        for l in &page.loads {
            for (vi, ..) in l.calls() {
                let name = &p.views[vi].name;
                let e = entries.iter().find(|e| e.kind == "view" && e.name == *name).unwrap();
                expected.extend(e.reads.iter().cloned());
                let direct: Vec<&str> = view_reads(&p.views[vi])
                    .into_iter()
                    .map(|t| p.schema.tables[t].name.as_str())
                    .collect();
                let mut listed: Vec<&str> = e.reads.iter().map(String::as_str).collect();
                listed.sort();
                let mut direct_sorted = direct.clone();
                direct_sorted.sort();
                assert_eq!(listed, direct_sorted, "{name}");
            }
        }
        let got = reads(&p, &page.path);
        for t in &expected {
            assert!(got.contains(t), "{}: {t} missing from {got:?}", page.path);
        }
        for t in got.iter() {
            assert!(expected.contains(t), "{}: {t} unexpected", page.path);
        }
    }
}
