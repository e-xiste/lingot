//! Budget de lecture d'une exécution (`[server] max_rows_read`) : une vue ou
//! une action qui lit plus de lignes s'arrête avec le code `too_costly`,
//! quelle que soit la requête. Rapport n° 9 du testeur : une jointure peu
//! sélective derrière un parcours déclaré tenait un cœur sans fin.
//!
//! Le budget est global au processus : ce fichier est seul dans le sien.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
use lingot_store::value::Value;

const TOML: &str = "name = \"b\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/b.redb\"\n";

const SOURCE: &str = "
table items (id id primary key, kind int not null, name text not null);
action add(kind int, name text) as begin insert into items (kind, name) values (:kind, :name); end;
policy add: public;
view by_name() as select i.id, i.name from items i order by lower(i.name) desc limit 3 scan (items);
policy by_name: public;
view pairs() as
  select a.id, b.id as other from items a join items b on b.kind = a.kind
  where length(b.name) > 99 order by a.id limit 5 scan (items);
policy pairs: public;
view of_kind(kind int) returns one as select count(*) as n from items i where i.kind = :kind;
policy of_kind: public;
view named_of_kind(kind int) returns one as select count(i.name) as n from items i where i.kind = :kind;
policy named_of_kind: public;
action count_kind(kind int) as
begin
  let n = select count(*) from items i where i.kind = :kind;
  return :n as n;
end;
policy count_kind: public;
action count_twice(kind int) as
begin
  let n = select count(*) from items i where i.kind = :kind;
  let m = select count(*) from items i where i.kind = :kind;
  return :n + :m as n;
end;
policy count_twice: public;
page \"/login\" () render \"login.html\";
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

#[test]
fn an_execution_stops_at_its_row_budget() {
    let app = app("budget");
    for i in 0..300 {
        app.act("add", &[Value::Int(i % 2), text(&format!("n{i:03}"))], None)
            .unwrap();
    }
    let costly = failed("too_costly");
    // Sous le budget : tout répond, et le tri borné par `limit` rend les
    // mêmes lignes qu'un tri complet (300 lignes pour 3 rendues).
    lingot_exec::set_row_budget(100_000);
    let top = app.view_at("by_name", &[], None, None).unwrap().rows;
    assert_eq!(
        top.iter().map(|r| r[1].clone()).collect::<Vec<_>>(),
        [text("n299"), text("n298"), text("n297")]
    );
    assert_eq!(app.view_at("pairs", &[], None, None).unwrap().rows.len(), 0);
    assert_eq!(
        app.view_at("of_kind", &[Value::Int(1)], None, None).unwrap().rows,
        [[Value::Int(150)]]
    );
    // Budget de 200 lignes : le parcours trié (300 lignes), la jointure peu
    // sélective (300 × 150) et l'action s'arrêtent ; l'agrégat de 150 passe.
    lingot_exec::set_row_budget(200);
    assert_eq!(app.view_at("by_name", &[], None, None).err(), Some(costly.clone()));
    assert_eq!(app.view_at("pairs", &[], None, None).err(), Some(costly.clone()));
    assert_eq!(
        app.view_at("of_kind", &[Value::Int(1)], None, None).unwrap().rows,
        [[Value::Int(150)]]
    );
    lingot_exec::set_row_budget(100);
    // Règle du 20 décembre 2026 (issue #29) : `count(*)` lit l'index compté,
    // une entrée par valeur de `kind`, et passe sous tout budget. Un agrégat
    // qui lit une colonne `text` charge encore ses 150 lignes, et s'arrête.
    assert_eq!(
        app.view_at("of_kind", &[Value::Int(1)], None, None).unwrap().rows,
        [[Value::Int(150)]]
    );
    assert_eq!(
        app.view_at("named_of_kind", &[Value::Int(1)], None, None).err(),
        Some(costly.clone())
    );
    assert_eq!(app.act("count_kind", &[Value::Int(1)], None).err(), Some(costly));
    // Le budget se compte par exécution : la suivante repart de zéro.
    lingot_exec::set_row_budget(200);
    assert!(app.act("count_kind", &[Value::Int(1)], None).is_ok());
    // Mais il vaut pour toute l'action, pas pour chacune de ses instructions
    // (rapport n° 10 du testeur) : deux lectures de 150 lignes en dépassent 200.
    assert_eq!(
        app.act("count_twice", &[Value::Int(1)], None).err(),
        Some(failed("too_costly"))
    );
    lingot_exec::set_row_budget(300);
    assert_eq!(
        app.act("count_twice", &[Value::Int(1)], None).unwrap(),
        [Value::Int(300)]
    );
}
