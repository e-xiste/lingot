//! Recherche géographique (8 décembre 2026) : `within(x.lat, x.lon, :lat,
//! :lon, :km)` et `inside(x.lat, x.lon, :south, :west, :north, :east)` au
//! premier niveau du `where` d'une vue, sur deux colonnes `decimal` de sa
//! première table. L'index de cellules est déduit, partitionné par les
//! égalités de la vue, comme celui de `matches`, et sous la même règle
//! d'accès. Tout autre usage est E0226, avec une correction qui compile.

use lingot_check::ir::{Access, CExpr, ColType, GeoShape, SearchOrder, Ty};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table maps (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table places (
  id id primary key,
  map_id id not null references maps(id) on delete cascade,
  name text not null,
  lat decimal(6) not null,
  lon decimal(6) not null,
  stars int not null default 0
);
table mine (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  lat decimal(6),
  lon decimal(6)
);
table spots (
  id id primary key,
  name text not null,
  lat decimal(5),
  lon decimal(5)
) with history;
predicate owns(m id) as exists (select 1 from maps x where x.id = :m and x.owner = session.user_id);

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    }
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn errs(extra: &str) -> Vec<(String, String, String)> {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra} should be refused");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

#[track_caller]
fn refused(extra: &str, code: &str, words: &str) -> (String, String) {
    let all = errs(extra);
    let Some((_, m, f)) = all.iter().find(|e| e.0 == code) else {
        panic!("expected {code} for {extra}, got {all:#?}");
    };
    assert!(m.contains(words) || f.contains(words), "{words:?} not in {m} / {f}");
    (m.clone(), f.clone())
}

const NEAR: &str = "view near(map_id id, lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, p.name, distance from places p
  where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 20;
policy near: owns(:map_id);";

#[test]
fn a_bounded_search_compiles_and_derives_a_partitioned_cell_index() {
    let p = ok(NEAR);
    let v = &p.views[p.view("near").unwrap()];
    let st = &v.query.steps[0];
    let Access::Search {
        search,
        eq_cols,
        order,
        geo: Some(g),
        ..
    } = &st.access
    else {
        panic!("{:?}", st.access)
    };
    assert_eq!(*order, SearchOrder::Distance);
    assert_eq!(g.shape, GeoShape::Within);
    assert_eq!(g.scales, [6, 6, 3]);
    let t = &p.schema.tables[st.table];
    assert_eq!(t.cols[eq_cols[0]].name, "map_id");
    let def = &t.searches[*search];
    assert!(def.geo);
    assert_eq!(p.schema.trees[def.tree], "i/places/map_id+geo(lat,lon)");
    assert!(v.query.sort.is_empty());
    assert!(p.schema.fingerprint().1.contains("i/places/map_id+geo(lat,lon) geo"));
    // `distance` : un `decimal(3)` en kilomètres, jamais nul, nommé
    // `distance`.
    assert_eq!(v.out[2].name, "distance");
    assert_eq!(v.query.project[2], CExpr::Distance(st.slot));
    assert_eq!(v.out[2].ty, Ty::Scalar(ColType::Decimal(3)));
}

#[test]
fn a_rectangle_and_a_radius_share_the_index_and_order_by_id() {
    let p = ok(&format!(
        "{NEAR}
view in_box(map_id id, south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select p.id, p.name from places p
  where p.map_id = :map_id and p.stars >= 2 and inside(p.lat, p.lon, :south, :west, :north, :east)
  order by p.id desc limit 50;
policy in_box: owns(:map_id);
view newest_near(map_id id, lat decimal(6), lon decimal(6)) as
  select p.id, round(distance, 1) as km from places p
  where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5)
  order by p.id desc page 10;
policy newest_near: owns(:map_id);"
    ));
    let t = p.schema.tables.iter().find(|t| t.name == "places").unwrap();
    assert_eq!(t.searches.len(), 1, "one index for the three views");
    let v = &p.views[p.view("in_box").unwrap()];
    let Access::Search {
        order, geo: Some(g), ..
    } = &v.query.steps[0].access
    else {
        panic!()
    };
    assert_eq!((*order, g.shape), (SearchOrder::Recent, GeoShape::Inside));
    // Une inégalité reste un filtre.
    assert_eq!(v.query.steps[0].on.len(), 1);
    let v = &p.views[p.view("newest_near").unwrap()];
    assert_eq!(v.out[1].ty, Ty::Scalar(ColType::Decimal(1)));
    // Sans partition : un autre index ; un texte et des lieux : deux index.
    let p = ok("view all_near(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(p.lat, p.lon, :lat, :lon, 10) order by distance, p.id page 5;
policy all_near: public;
view words(q text) as
  select p.id from places p where matches(p.name, :q) order by p.id desc page 5;
policy words: public;");
    let t = p.schema.tables.iter().find(|t| t.name == "places").unwrap();
    assert_eq!(t.searches.len(), 2);
    assert_eq!(t.searches.iter().filter(|x| x.geo).count(), 1);
    assert!(p.schema.trees.iter().any(|n| n == "i/places/geo(lat,lon)"));
}

#[test]
fn a_search_bounded_by_the_session_compiles_under_authenticated() {
    ok("view mine_near(lat decimal(6), lon decimal(6), km int) as
  select m.id, distance from mine m
  where m.owner = session.user_id and within(m.lat, m.lon, :lat, :lon, :km)
  order by distance, m.id page 20;
policy mine_near: authenticated;");
}

#[test]
fn an_unbounded_search_is_public_or_operator_only() {
    ok("view spots_near(lat decimal(6), lon decimal(6)) as
  select s.id, s.name, distance from spots s where within(s.lat, s.lon, :lat, :lon, 2.5)
  order by distance, s.id page 20;
policy spots_near: public;");
    ok(
        "view all_places(s decimal(6), w decimal(6), n decimal(6), e decimal(6)) as
  select p.id from places p where inside(p.lat, p.lon, :s, :w, :n, :e)
  order by p.id desc page 20;
policy all_places: operator;",
    );
    let (m, f) = refused(
        "view leak(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(p.lat, p.lon, :lat, :lon, 5)
  order by distance, p.id page 20;
policy leak: authenticated;",
        "E0226",
        "searches all of `places`",
    );
    assert!(m.contains("`authenticated`"), "{m}");
    assert!(f.contains("p.map_id = :map_id and within(...)"), "{f}");
    let (_, f) = refused(
        "view leak(lat decimal(6), lon decimal(6)) as
  select m.id from mine m where inside(m.lat, m.lon, :lat, :lon, :lat, :lon)
  order by m.id desc page 20;
policy leak: authenticated;",
        "E0226",
        "searches all of `mine`",
    );
    assert!(f.contains("m.owner = session.user_id and inside(...)"), "{f}");
    // La correction proposée compile.
    ok("view leak(lat decimal(6), lon decimal(6)) as
  select m.id from mine m where m.owner = session.user_id and inside(m.lat, m.lon, :lat, :lon, :lat, :lon)
  order by m.id desc page 20;
policy leak: authenticated;");
    ok("view leak(map_id id, lat decimal(6), lon decimal(6)) as
  select p.id from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5)
  order by distance, p.id page 20;
policy leak: owns(:map_id);");
    // Une égalité à un littéral ne borne pas.
    refused(
        "view leak2(lat decimal(6), lon decimal(6)) as
  select p.id from places p where p.stars = 3 and within(p.lat, p.lon, :lat, :lon, 5)
  order by distance, p.id page 20;
policy leak2: authenticated;",
        "E0226",
        "searches all of `places`",
    );
}

#[test]
fn only_two_decimal_columns_of_the_first_table_are_searched() {
    let (_, f) = refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(p.stars, p.lon, :lat, :lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0226",
        "is not a `decimal`",
    );
    assert!(f.contains("decimal(6)"), "{f}");
    refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(p.lat, p.lat, :lat, :lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0226",
        "same column",
    );
    refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select p.id from places p join maps m on m.id = p.map_id
  where within(p.lat, m.id, :lat, :lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0226",
        "first table",
    );
    refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(:lat, :lon, p.lat, p.lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0226",
        "is a column of the searched table",
    );
    refused(
        "view f(lat decimal(6)) as
  select p.id from places p where within(p.lat, p.lon, :lat, p.lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0226",
        "reads a column",
    );
    refused(
        "view f(lat text, lon decimal(6)) as
  select p.id from places p where within(p.lat, p.lon, :lat, :lon, 5) order by distance, p.id page 20;
policy f: public;",
        "E0205",
        "within",
    );
    refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select p.id from places p where within(p.lat, p.lon, :lat, :lon) order by distance, p.id page 20;
policy f: public;",
        "E0204",
        "within",
    );
    refused(
        "view f(lat decimal(6)) as
  select p.id from places p where inside(p.lat, p.lon, :lat, :lat, :lat) order by p.id desc page 20;
policy f: public;",
        "E0204",
        "inside",
    );
    refused(
        "view f(lat decimal(6), lon decimal(6)) as
  select h.id from history(spots) h where within(h.lat, h.lon, :lat, :lon, 5) order by h.id desc page 20;
policy f: operator;",
        "E0226",
        "cannot search `history(spots)`",
    );
}

#[test]
fn within_and_inside_are_top_level_conditions_of_a_view_only() {
    let misplaced = "only a condition of its own";
    for extra in [
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and (within(p.lat, p.lon, :lat, :lon, 5) or p.stars > 3) order by p.id desc page 20; policy f: owns(:map_id);",
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and not inside(p.lat, p.lon, :lat, :lon, :lat, :lon) order by p.id desc page 20; policy f: owns(:map_id);",
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id, within(p.lat, p.lon, :lat, :lon, 5) as near from places p where p.map_id = :map_id order by p.id desc page 20; policy f: owns(:map_id);",
        "view f(lat decimal(6), lon decimal(6)) as select m.id from maps m where m.owner = session.user_id and exists (select 1 from places p where p.map_id = m.id and within(p.lat, p.lon, :lat, :lon, 5)) order by m.id limit 5; policy f: authenticated;",
        "action a(map_id id, lat decimal(6), lon decimal(6)) as begin check exists (select 1 from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5)) else 'none'; end; policy a: owns(:map_id);",
        "view f(map_id id, lat decimal(6)) as select p.id from places p where p.map_id = :map_id order by p.id page 20; policy f: owns(:map_id) and within(:lat, :lat, :lat, :lat, 5);",
    ] {
        refused(extra, "E0226", misplaced);
    }
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6), q text) as select p.id from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) and matches(p.name, :q) order by p.id desc page 20; policy f: owns(:map_id);",
        "E0226",
        "searches once",
    );
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) and inside(p.lat, p.lon, :lat, :lon, :lat, :lon) order by p.id desc page 20; policy f: owns(:map_id);",
        "E0226",
        "searches once",
    );
    // Aucun prédicat ne prend ces noms.
    for name in ["within", "inside"] {
        let all = errs(&format!(
            "predicate {name}(x id) as exists (select 1 from maps m where m.id = :x and m.owner = session.user_id);"
        ));
        assert!(!all.is_empty());
    }
}

#[test]
fn a_geographic_search_orders_by_distance_or_newest_first() {
    for order in [
        "order by distance desc, p.id",
        "order by distance, p.id desc",
        "order by distance",
        "order by p.id",
        "order by p.name, p.id",
    ] {
        refused(
            &format!(
                "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) {order} page 20; policy f: owns(:map_id);"
            ),
            "E0226",
            "order by distance, p.id",
        );
    }
    for order in ["order by distance, p.id", "order by p.id", "order by p.name, p.id"] {
        refused(
            &format!(
                "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and inside(p.lat, p.lon, :lat, :lon, :lat, :lon) {order} page 20; policy f: owns(:map_id);"
            ),
            "E0226",
            "order by p.id desc",
        );
    }
    // `distance` ne se lit que dans une vue qui cherche par `within`.
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id, distance from places p where p.map_id = :map_id and inside(p.lat, p.lon, :lat, :lon, :lat, :lon) order by p.id desc page 20; policy f: owns(:map_id);",
        "E0210",
        "`within(...)`",
    );
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id, p.stars as distance from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) order by distance, p.id page 20; policy f: owns(:map_id);",
        "E0226",
        "`distance`",
    );
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select count(*) as n from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) order by p.id desc limit 1; policy f: owns(:map_id);",
        "E0226",
        "aggregate",
    );
    refused(
        "view f(map_id id, lat decimal(6), lon decimal(6)) as select p.id from places p where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, 5) order by distance, p.id limit 20 scan (places); policy f: owns(:map_id);",
        "E0406",
        "searched area",
    );
    // Une colonne nommée `distance` se lit qualifiée, comme toute colonne.
    ok("table trips (id id primary key, distance int not null);
view trips_list(id id) returns one as select t.id, t.distance from trips t where t.id = :id;
policy trips_list: public;");
}
