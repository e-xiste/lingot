//! Filtre facultatif servi par un index (retours d'Atlas v0.3, 28 décembre
//! 2026) : `(:p is null or c.col = :p)` sur la table menante. Paramètre
//! donné, la vue lit l'intervalle de l'index (col, ordre) au lieu de
//! parcourir toute la table en filtrant. Les pages, à l'endroit puis à
//! rebours, sont comparées à un calcul naïf, avec et sans les paramètres,
//! pour l'ordre écrit et pour un tri déclaré.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{BEFORE, run_view};
use lingot_store::Store;

const TOML: &str = "name = \"opt\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n";

const SOURCE: &str = "
table cities (id id primary key, name text not null, country text not null, kind text not null, population int not null);
action add(name text, country text, kind text, population int) as
begin
  insert into cities (name, country, kind, population) values (:name, :country, :kind, :population);
end;
policy add: public;
view cities_page(country text = null, kind text = null) as
  select c.id, c.name, c.country, c.kind, c.population
  from cities c
  where (:country is null or c.country = :country)
    and (:kind is null or c.kind = :kind)
  order by c.population desc, c.id
  page 9 sort (name) scan (cities);
policy cities_page: public;
";

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store }
}

fn ids(rows: &[Vec<Value>]) -> Vec<u64> {
    rows.iter()
        .map(|r| match r[0] {
            Value::Id(n) => n,
            ref v => panic!("{v:?}"),
        })
        .collect()
}

/// Toutes les pages, à l'endroit ; puis, de la dernière, toutes à rebours.
fn walk(app: &App, v: &View, params: &[Value]) -> (Vec<u64>, Vec<u64>) {
    let r = app.store.read().unwrap();
    let mut forward = Vec::new();
    let mut pages: Vec<Vec<u64>> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let res = run_view(&app.p.schema, &r, v, params, None, cursor.as_deref(), now()).unwrap();
        let page = ids(&res.rows);
        forward.extend(&page);
        pages.push(page);
        match res.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
        assert!(pages.len() < 1000, "no end");
    }
    let mut backward = Vec::new();
    let mut at = pages.len() - 1;
    let mut cur = run_view(&app.p.schema, &r, v, params, None, cursor.as_deref(), now()).unwrap();
    backward.splice(0..0, ids(&cur.rows));
    while let Some(prev) = cur.prev_cursor.clone() {
        let c = format!("{BEFORE}{prev}");
        cur = run_view(&app.p.schema, &r, v, params, None, Some(&c), now()).unwrap();
        at -= 1;
        assert_eq!(ids(&cur.rows), pages[at], "page {at} read backward");
        backward.splice(0..0, ids(&cur.rows));
    }
    assert_eq!(at, 0);
    (forward, backward)
}

fn opt(s: Option<&str>) -> Value {
    s.map_or(Value::Null, text)
}

#[test]
fn an_optional_equality_reads_its_index_and_keeps_every_page() {
    let app = app("optional-filter");
    let countries = ["FR", "DE", "IT", "ES", "PT", "BE", "NL", "LU"];
    let mut rows: Vec<(u64, String, String, String, i64)> = Vec::new();
    for n in 0..1500u64 {
        // Le Luxembourg est rare : 1 ville sur 100.
        let country = if n % 100 == 7 {
            "LU"
        } else {
            countries[(n as usize * 5) % 7]
        };
        let kind = if n % 3 == 0 { "town" } else { "village" };
        let name = format!("c{:04}", (n * 7919) % 1500);
        let pop = ((n * 104_729) % 50_000) as i64;
        app.act("add", &[text(&name), text(country), text(kind), Value::Int(pop)], None)
            .unwrap();
        rows.push((n + 1, name, country.into(), kind.into(), pop));
    }
    let v = &app.p.views[app.p.view("cities_page").unwrap()];
    assert_eq!(v.filtered.len(), 2, "one variant per optional filter");
    let by_name = &v.sorts.iter().find(|s| s.0 == "name").unwrap().1;
    assert_eq!(by_name.filtered.len(), 2, "a declared sort has its variants too");
    for (country, kind) in [
        (None, None),
        (Some("FR"), None),
        (Some("LU"), None),
        (None, Some("town")),
        (Some("DE"), Some("town")),
        (Some("XX"), None),
    ] {
        let keep =
            |r: &&(u64, String, String, String, i64)| country.is_none_or(|c| r.2 == c) && kind.is_none_or(|k| r.3 == k);
        let params = [opt(country), opt(kind)];
        let mut want: Vec<&(u64, String, String, String, i64)> = rows.iter().filter(keep).collect();
        want.sort_by_key(|r| (std::cmp::Reverse(r.4), r.0));
        let want: Vec<u64> = want.iter().map(|r| r.0).collect();
        let (f, b) = walk(&app, v, &params);
        assert_eq!(f, want, "{country:?} {kind:?}");
        assert_eq!(b, want, "{country:?} {kind:?} backward");
        let mut named: Vec<&(u64, String, String, String, i64)> = rows.iter().filter(keep).collect();
        named.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
        let named: Vec<u64> = named.iter().map(|r| r.0).collect();
        let (f, b) = walk(&app, by_name, &params);
        assert_eq!(f, named, "sort=name {country:?} {kind:?}");
        assert_eq!(b, named, "sort=name {country:?} {kind:?} backward");
    }
    // Un pays rare : sa page lit ses lignes (15 villes), pas la table.
    let r = app.store.read().unwrap();
    let res = run_view(&app.p.schema, &r, v, &[text("LU"), Value::Null], None, None, now()).unwrap();
    assert_eq!(res.rows.len(), 9);
    assert!(res.rows_read < 20, "rows read: {}", res.rows_read);
    // Sans paramètre, la vue d'avant : l'ordre de la population, filtré.
    let res = run_view(&app.p.schema, &r, v, &[Value::Null, Value::Null], None, None, now()).unwrap();
    assert_eq!(res.rows.len(), 9);
}

#[test]
fn explain_shows_the_plan_of_each_optional_filter() {
    let app = app("optional-explain");
    let e = lingot_check::report::explain(&app.p, "cities_page").unwrap();
    let text = e.plan.join("\n");
    assert!(
        text.contains("When `:country` is not null (optional filter served by an index)\n  IndexRange cities using i/cities/country+population~desc where country = :country"),
        "{text}"
    );
    assert!(text.contains("Sort `name`, with an optional filter"), "{text}");
    assert!(e.indexes.iter().any(|i| i == "i/cities/kind+name"), "{:?}", e.indexes);
}
