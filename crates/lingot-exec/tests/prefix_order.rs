//! Suggestion par préfixe dans l'ordre d'un autre index (issue #32) :
//! `starts_with(c.name, :q) order by c.population desc limit 10`. Un préfixe
//! fréquent suit l'index de population et s'arrête à la dixième ligne ; un
//! préfixe rare présélectionne ses lignes par l'index du nom. Chaque réponse
//! est comparée à un calcul naïf en mémoire.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_view;
use lingot_store::Store;

const TOML: &str = "name = \"atlas\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/atlas.redb\"\n";

const SOURCE: &str = "
table cities (
  id id primary key,
  name text not null,
  population int not null
);
action add(name text, population int) as
begin
  insert into cities (name, population) values (:name, :population);
end;
policy add: authenticated;

view suggest(q text = null) as
  select c.id from cities c
  where starts_with(c.name, :q)
  order by 0 - c.population, c.id
  limit 10 scan (cities);
policy suggest: public;

view suggest_desc(q text) as
  select c.id from cities c
  where starts_with(c.name, :q)
  order by c.population desc, c.id
  limit 10 scan (cities);
policy suggest_desc: public;

view smallest(q text) as
  select c.id from cities c
  where starts_with(c.name, lower(:q))
  order by c.population, c.id
  limit 4 scan (cities);
policy smallest: public;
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

#[test]
fn a_prefix_view_follows_the_order_index_and_preselects_rare_prefixes() {
    let app = app("prefix-order");
    let me = app.user("a@x.io");
    // 3 000 villes : « sa… » pour près de la moitié, quelques « zq… »,
    // des populations qui se répètent (départage par `id`).
    let mut cities: Vec<(u64, String, i64)> = Vec::new();
    for n in 0..3000u64 {
        let name = match n % 7 {
            0..=2 => format!("sa{}", n % 97),
            3 => format!("b{}", n % 13),
            4 if n % 300 == 4 => format!("zq{n}"),
            _ => format!("m{}", n % 31),
        };
        let pop = ((n * 7919) % 1543) as i64;
        app.act("add", &[text(&name), Value::Int(pop)], Some(me)).unwrap();
        cities.push((n + 1, name, pop));
    }
    let r = app.store.read().unwrap();
    for view in ["suggest", "suggest_desc"] {
        let v = &app.p.views[app.p.view(view).unwrap()];
        let st = &v.query.steps[0];
        assert!(
            matches!(
                st.prefilter.as_ref().map(|p| p.terms.as_slice()),
                Some([PreTerm::Prefix { .. }])
            ),
            "{view}: {:?}",
            st.prefilter
        );
        assert!(v.query.sort.is_empty(), "{view} sorts in memory");
        for q in [
            "sa", "sa1", "sa42", "b", "b1", "m3", "zq", "zq2", "zq1804", "x", "", "s", "sa96",
        ] {
            let mut want: Vec<&(u64, String, i64)> = cities.iter().filter(|c| c.1.starts_with(q)).collect();
            want.sort_by_key(|c| (std::cmp::Reverse(c.2), c.0));
            let want: Vec<u64> = want.iter().take(10).map(|c| c.0).collect();
            let res = run_view(&app.p.schema, &r, v, &[text(q)], None, None, now()).unwrap();
            assert_eq!(ids(&res.rows), want, "{view} q={q}");
            // Fréquent : l'index de population, arrêté tôt. Rare : la
            // présélection (au plus 4 096 lignes, moins dans une petite
            // table), puis ses lignes. Jamais toute la table.
            assert!(res.rows_read < 400, "{view} q={q}: rows read {}", res.rows_read);
        }
    }
    // `starts_with(x, null)` n'est vrai pour aucune ligne.
    let v = &app.p.views[app.p.view("suggest").unwrap()];
    let res = run_view(&app.p.schema, &r, v, &[Value::Null], None, None, now()).unwrap();
    assert!(res.rows.is_empty());
    // Ordre croissant, préfixe calculé.
    let v = &app.p.views[app.p.view("smallest").unwrap()];
    for q in ["SA", "Zq", "b12"] {
        let l = q.to_lowercase();
        let mut want: Vec<&(u64, String, i64)> = cities.iter().filter(|c| c.1.starts_with(&l)).collect();
        want.sort_by_key(|c| (c.2, c.0));
        let want: Vec<u64> = want.iter().take(4).map(|c| c.0).collect();
        let res = run_view(&app.p.schema, &r, v, &[text(q)], None, None, now()).unwrap();
        assert_eq!(ids(&res.rows), want, "smallest q={q}");
    }
}
