//! Composants d'interface, tranche 3 (9 décembre 2026) : tri déclaré
//! (`sort (...)`, E0410), tableau de données et pagination liés à un
//! chargement de la page (E0522), fil d'Ariane, étapes, progression,
//! squelette, menu latéral.

use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"geo\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SCHEMA: &str = "
enum region ('africa', 'europe');
table countries (id id primary key, name text not null, code int not null, region region, zones int not null);
";

const VIEW: &str = "
view list(q text = null) as
  select c.id, c.name, c.code, c.region, c.zones from countries c
  where (:q is null or contains(lower(c.name), lower(:q)))
  order by c.name, c.id
  page 10 max 50 sort (name, code, region)
  scan (countries);
policy list: public;
";

const PAGE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (q text = null, sort text = null, cursor text = null)
  load countries = list(q => :q, sort => :sort, cursor => :cursor)
  render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Geo</title></head><body>{{> content}}</body></html>";

const TABLE: &str = "<h1>Countries</h1>
<table ui=\"datatable striped hover\">
  <thead><tr><th ui=\"sort name\">Name</th><th ui=\"sort code\">Code</th><th>Zones</th></tr></thead>
  <tbody>{{#each countries.rows as c}}<tr><td>{{c.name}}</td><td>{{c.code}}</td><td>{{c.zones}}</td></tr>{{else}}<tr><td colspan=\"3\" ui=\"empty\">None</td></tr>{{/each}}</tbody>
</table>
<nav ui=\"paginator countries\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>";

const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";

fn run(src: &str, home: &str) -> Checked {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), src.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn codes(src: &str, home: &str) -> Vec<&'static str> {
    run(src, home).errors.iter().map(|e| e.code).collect()
}

fn app(view: &str, page: &str) -> String {
    format!("{SCHEMA}{view}{page}")
}

#[test]
fn a_sortable_table_and_its_paginator_check() {
    let res = run(&app(VIEW, PAGE), TABLE);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let v = p.views.iter().find(|v| v.name == "list").unwrap();
    let keys: Vec<&str> = v.sorts.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(keys, ["name", "-name", "code", "-code", "region", "-region"]);
    assert_eq!(v.default_sort.as_deref(), Some("name"));
    // Une clé inconnue n'a pas de plan : jamais de requête faite de la donnée.
    assert!(v.sorted(Some("zones")).is_err());
    assert!(v.sorted(Some("name; drop")).is_err());
    assert!(v.sorted(Some("--name")).is_err());
    assert!(v.sorted(Some("")).is_ok() && v.sorted(None).is_ok());
    // Chaque variante est servie par un index déclaré, sans tri en mémoire.
    let plan = lingot_check::report::explain(&p, "list").unwrap().plan.join("\n");
    assert!(plan.contains("Sort `-code` (parameter `sort=-code`)"), "{plan}");
    // Issue #9 (21 décembre 2026) : `-code` départage par l'identifiant
    // croissant ; l'index déduit ne porte plus `id~desc`.
    assert!(plan.contains("i/countries/code~desc (declared scan)"), "{plan}");
    assert!(!plan.contains("Sort in memory"), "{plan}");
    // La feuille garde les classes du tableau et de la pagination.
    let css = String::from_utf8_lossy(&p.stylesheet.as_ref().unwrap().css).to_string();
    for class in [
        ".ui-datatable-wrap",
        ".ui-datatable-sort",
        ".ui-paginator",
        ".ui-datatable-striped",
        ".ui-empty",
    ] {
        assert!(css.contains(class), "{class}");
    }
    assert!(!css.contains(".ui-steps"), "unused component kept");
}

#[test]
fn sort_errors_are_e0410() {
    let with = |s: &str| app(&VIEW.replace("sort (name, code, region)", s), PAGE);
    // Colonne inconnue, avec la plus proche.
    let res = run(&with("sort (nam)"), TABLE);
    let e = res.errors.iter().find(|e| e.code == "E0410").expect("E0410");
    assert!(e.fix.contains("`name`"), "{e:?}");
    // Doublon, `id`, trop de colonnes.
    assert!(codes(&with("sort (name, name)"), TABLE).contains(&"E0410"));
    assert!(codes(&with("sort (id)"), TABLE).contains(&"E0410"));
    let many = "sort (name, code, region, zones, c1, c2, c3, c4, c5)";
    assert!(codes(&with(many), TABLE).contains(&"E0410"));
    // `sort` sur une vue `returns one`.
    let one = "view one(id id) returns one as select c.id, c.name from countries c where c.id = :id sort (name); policy one: public;";
    assert!(codes(&app(&format!("{VIEW}{one}"), PAGE), TABLE).contains(&"E0410"));
    // Après `sort`, plus de `page` ni de `limit`.
    assert!(codes(&with("sort (name) page 5"), TABLE).contains(&"E0101"));
}

#[test]
fn a_view_with_sort_reserves_the_parameter() {
    let v = VIEW.replace("view list(q text = null)", "view list(q text = null, sort text = null)");
    let got = codes(&app(&v, PAGE), TABLE);
    assert!(got.contains(&"E0207"), "{got:?}");
}

#[test]
fn tables_and_paginators_are_tied_to_a_load() {
    let page_without = |what: &str| PAGE.replace(what, "");
    // Le gabarit trie par une colonne que la vue ne déclare pas.
    let t = TABLE.replace("<th>Zones</th>", "<th ui=\"sort zones\">Zones</th>");
    let res = run(&app(VIEW, PAGE), &t);
    let e = res.errors.iter().find(|e| e.code == "E0522").expect("E0522");
    assert!(e.message.contains("`zones`"), "{e:?}");
    // La vue ne déclare aucun tri.
    let unsorted = VIEW.replace(" sort (name, code, region)", "");
    let page = PAGE.replace(", sort => :sort", "");
    assert!(codes(&app(&unsorted, &page), TABLE).contains(&"E0522"));
    // La page ne passe pas `sort` à la vue.
    assert!(codes(&app(VIEW, &page_without(", sort => :sort")), TABLE).contains(&"E0522"));
    // La pagination nomme un chargement inconnu, ou la page ne passe pas de curseur.
    let t = TABLE.replace("paginator countries", "paginator contries");
    let res = run(&app(VIEW, PAGE), &t);
    let e = res.errors.iter().find(|e| e.code == "E0522").expect("E0522");
    assert!(e.fix.contains("`countries`"), "{e:?}");
    assert!(codes(&app(VIEW, &page_without(", cursor => :cursor")), TABLE).contains(&"E0522"));
    // Une vue `limit n` n'a qu'une page.
    let limited = VIEW.replace("page 10 max 50", "limit 10");
    let page = PAGE.replace(", cursor => :cursor", "");
    let got = codes(&app(&limited, &page), TABLE);
    assert!(got.contains(&"E0522"), "{got:?}");
}

#[test]
fn structural_rules_of_the_new_components() {
    let src = app(VIEW, PAGE);
    let bad = [
        // Lien de pagination sans `rel`, avec un `href`, pagination sans `next`.
        TABLE.replace("<a rel=\"first\">", "<a>"),
        TABLE.replace("<a rel=\"next\">", "<a rel=\"next\" href=\"/x\">"),
        TABLE.replace("<a rel=\"next\">Next</a>", ""),
        // En-tête triable hors d'un tableau, ou qui porte `aria-sort`.
        format!("{TABLE}<p><span ui=\"sort name\">x</span></p>"),
        TABLE.replace("<th ui=\"sort name\">", "<th ui=\"sort name\" aria-sort=\"none\">"),
        // Fil d'Ariane et étapes sans élément courant.
        format!("{TABLE}<nav ui=\"breadcrumb\" aria-label=\"B\"><ol><li><a href=\"/\">Home</a></li></ol></nav>"),
        format!("{TABLE}<ol ui=\"steps\"><li>One</li><li>Two</li></ol>"),
    ];
    for t in &bad {
        let got = codes(&src, t);
        assert!(got.contains(&"E0517"), "{got:?} for {t}");
    }
    // Navigations sans nom, en-tête triable sans texte.
    for t in [
        TABLE.replace(" aria-label=\"Pages\"", ""),
        format!("{TABLE}<nav ui=\"sidenav\"><a href=\"/\">Home</a></nav>"),
        TABLE.replace(">Name</th>", "></th>"),
    ] {
        let got = codes(&src, &t);
        assert!(got.contains(&"E0518"), "{got:?} for {t}");
    }
    // Les mêmes, bien écrits.
    let good = format!(
        "{TABLE}<nav ui=\"breadcrumb\" aria-label=\"B\"><ol><li><a href=\"/\">Home</a></li><li><span aria-current=\"page\">Here</span></li></ol></nav>\
         <ol ui=\"steps\"><li><a href=\"/\">One</a></li><li aria-current=\"step\"><span>Two</span></li></ol>\
         <nav ui=\"sidenav\" aria-label=\"Sections\"><p>Group</p><a href=\"/\" aria-current=\"page\">Home</a><hr></nav>\
         <label ui=\"label\" for=\"up\">Upload</label><progress ui=\"progress success\" id=\"up\" max=\"10\" value=\"3\">3</progress>\
         <label ui=\"label\">Disk <meter ui=\"meter\" min=\"0\" max=\"10\" value=\"3\">3</meter></label>\
         <div ui=\"skeleton circle\" class=\"size-12\"></div><div ui=\"empty\"><p>Nothing</p></div>"
    );
    let res = run(&src, &good);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    // Une barre de progression sans libellé.
    let got = codes(
        &src,
        &format!("{TABLE}<progress ui=\"progress\" max=\"10\" value=\"3\">3</progress>"),
    );
    assert!(got.contains(&"E0518"), "{got:?}");
}

#[test]
fn csv_downloads_and_or_calls_refuse_or_match_sorts() {
    // Règle changée le 28 décembre 2026 (issue #38, docs/08 « Exports :
    // `as json`, `max n`, `as csv plain`, tri choisi ») : un export suit le
    // tri que la route reçoit, parmi ceux que la vue déclare. Avant, E0605.
    let dl = "download \"/countries.csv\" (sort text = null) from list(sort => :sort) as csv;";
    let got = codes(&app(VIEW, &format!("{PAGE}{dl}")), TABLE);
    assert!(got.is_empty(), "{got:?}");
    // `cursor` reste refusé.
    let dl = "download \"/countries.csv\" (cursor text = null) from list(cursor => :cursor) as csv;";
    let got = codes(&app(VIEW, &format!("{PAGE}{dl}")), TABLE);
    assert!(got.contains(&"E0605"), "{got:?}");
}
