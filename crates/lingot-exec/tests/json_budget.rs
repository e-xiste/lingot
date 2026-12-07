//! Budget d'octets JSON d'une exécution (`JSON_BYTES_BUDGET`, 64 Mio) :
//! les lectures `json_*` et `json_each` comptent le texte qu'elles
//! parcourent, somme de toutes les exécutions d'une requête. Au-delà, la
//! vue ou l'action s'arrête avec `too_costly` et une action n'écrit rien.
//! Rapport n° 31, H1 : une lecture sur une ligne relue (jointure, `exists`
//! ou sous-requête corrélés) parcourait jusqu'à 64 Kio à chaque passage ;
//! une action publique tenait le fil d'écriture 47 s, une vue 55 s.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_syntax::json;
use std::time::{Duration, Instant};

const TOML: &str = "name = \"jb\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/jb.redb\"\n";

/// Huit (puis neuf) lectures `/n` sur 40 documents de 65 000 octets : la
/// cible au bout, chaque passage parcourt 64 999 octets.
fn reads(n: usize) -> String {
    (0..n)
        .map(|i| format!("let r{i} = select count(*) from docs d where d.shape = :s and json_int(d.raw, '/n') + json_int(d.raw, '/n') + json_int(d.raw, '/n') = 3;"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn source() -> String {
    format!(
        "
table docs (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, shape int not null, raw json);
table items (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, code text not null, raw json, unique (code));
table sink (id id primary key, k int, v int);

action put(shape int, raw json) as
begin
  insert into docs (shape, raw) values (:shape, :raw);
end;
policy put: authenticated;

action put_item(code text, raw json) as
begin
  insert into items (code, raw) values (:code, :raw);
end;
policy put_item: authenticated;

view joined(s int) as
  select a.id, json_int(b.raw, '/n') + json_int(b.raw, '/n') as n
  from docs a join docs b on b.shape = a.shape
  where a.shape = :s order by a.id limit 1000;
policy joined: public;

view sub(s int) as
  select d.id, (select count(*) from docs d2 where d2.shape = d.shape and json_int(d2.raw, '/n') = 2) as same
  from docs d where d.shape = :s order by d.id limit 1000;
policy sub: public;

view one_read(s int) as
  select d.id, json_int(d.raw, '/n') as n from docs d where d.shape = :s order by d.id limit 1000;
policy one_read: public;

view sink_at(k int) as select s.v from sink s where s.k = :k order by s.id limit 10;
policy sink_at: public;

action scan(doc json) as
begin
  insert into sink (k, v)
  select e.index, 1
  from json_each(:doc, '') e
  where exists (select 1 from docs d where d.owner = session.user_id and d.shape = json_int(e.value, '') and json_int(d.raw, '/n') = 2);
end;
policy scan: authenticated;

action join_one(doc json) as
begin
  insert into sink (k, v)
  select e.index, json_int(x.raw, '/n')
  from json_each(:doc, '') e
  join items x on x.code = json_text(e.value, '')
  where x.owner = session.user_id;
end;
policy join_one: authenticated;

action ingest(doc json) as
begin
  insert into sink (k, v)
  select e.index,
         json_int(e.value, '/0') + coalesce(json_int(e.value, '/1'), 0)
         + json_int(case when e.index >= 0 then :doc end, '/n')
         + coalesce(json_int(:doc, '/m'), 0)
  from json_each(:doc, '/items') e
  where json_int(e.value, '/0') is not null;
end;
policy ingest: public;

action eight(s int) as
begin
  {}
end;
policy eight: public;

action nine(s int) as
begin
  {}
end;
policy nine: public;

page \"/login\" () render \"login.html\";
",
        reads(8),
        reads(9)
    )
}

/// Un document de `len` octets exactement (forme compacte) dont le champ
/// `n` vaut 1 et vient en dernier.
fn big_doc(len: usize) -> Value {
    let text = format!("{{\"pad\":\"{}\",\"n\":1}}", "a".repeat(len - 16));
    let canon = json::canonical(&text).unwrap();
    assert_eq!(canon.len(), len);
    Value::text(&canon)
}

fn doc(text: &str) -> Value {
    Value::text(&json::canonical(text).unwrap())
}

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 256 << 20).unwrap();
    let app = App { p, store };
    assert_eq!(app.user("owner@example.test"), OWNER);
    let raw = big_doc(65_000);
    for _ in 0..40 {
        app.act("put", &[Value::Int(1), raw.clone()], Some(OWNER)).unwrap();
    }
    app.act("put_item", &[text("c"), raw], Some(OWNER)).unwrap();
    app
}

/// Borne d'une exécution qui atteint le budget : bien moins d'une seconde
/// en release (environ 0,1 s mesuré), 3 s dans le profil de test.
/// Le compte qui range les documents et ingère : depuis le rapport n° 32, une
/// ingestion ne lit que les lignes de l'utilisateur (E0409).
const OWNER: u64 = 1;

fn bound() -> Duration {
    if cfg!(debug_assertions) {
        Duration::from_secs(3)
    } else {
        Duration::from_millis(500)
    }
}

#[test]
fn reads_on_reread_rows_stop_at_the_json_budget() {
    let app = app("attacks");
    let costly = failed("too_costly");
    // Vue : jointure de 40 × 40 lignes, une lecture au bout de chaque
    // document joint (104 Mo).
    let t = Instant::now();
    assert_eq!(
        app.view_at("joined", &[Value::Int(1)], None, None).err(),
        Some(costly.clone())
    );
    assert!(t.elapsed() < bound(), "joined {:?}", t.elapsed());
    // Vue : sous-requête corrélée, même volume.
    let t = Instant::now();
    assert_eq!(
        app.view_at("sub", &[Value::Int(1)], None, None).err(),
        Some(costly.clone())
    );
    assert!(t.elapsed() < bound(), "sub {:?}", t.elapsed());

    // Actions : rien n'est écrit.
    let before = app.fingerprint();
    // `exists` corrélé sur 10 000 éléments (avant : 47,7 s).
    let scan = doc(&format!("[{}]", vec!["1"; 10_000].join(",")));
    let t = Instant::now();
    assert_eq!(app.act("scan", &[scan], Some(OWNER)).err(), Some(costly.clone()));
    assert!(t.elapsed() < bound(), "scan {:?}", t.elapsed());
    // Jointure par une clé `unique` à un seul document, relu 10 000 fois.
    let join = doc(&format!("[{}]", vec!["\"c\""; 10_000].join(",")));
    let t = Instant::now();
    assert_eq!(app.act("join_one", &[join], Some(OWNER)).err(), Some(costly.clone()));
    assert!(t.elapsed() < bound(), "join_one {:?}", t.elapsed());
    assert!(app.fingerprint() == before, "a refused action wrote rows");
}

/// Le budget vaut pour la somme des instructions d'une action : huit
/// instructions de 120 lectures de 64 999 octets (62,4 Mo) passent, neuf
/// (70,2 Mo) dépassent les 64 Mio.
#[test]
fn the_budget_is_shared_by_the_statements_of_an_action() {
    let app = app("shared");
    assert_eq!(app.act("eight", &[Value::Int(1)], None), Ok(vec![]));
    let before = app.fingerprint();
    assert_eq!(
        app.act("nine", &[Value::Int(1)], None).err(),
        Some(failed("too_costly"))
    );
    assert!(app.fingerprint() == before);
}

/// Usages ordinaires : une page de 40 documents de 65 000 octets lus au
/// bout ; 10 000 éléments de `json_each` lus chacun plusieurs fois, avec
/// l'enveloppe lue directement, par `coalesce` et par un `case` qui
/// dépend de l'élément (calcul unique par branche, rapport n° 31, B1).
#[test]
fn ordinary_reads_stay_under_the_budget() {
    let app = app("ordinary");
    let rows = app.view_at("one_read", &[Value::Int(1)], None, None).unwrap().rows;
    assert_eq!(rows.len(), 40);
    assert!(rows.iter().all(|r| r[1] == Value::Int(1)));

    // Éléments `[0]` à `[9]`, enveloppe `n` et `m` au bout d'un document
    // de près de 64 Kio.
    let items: Vec<String> = (0..10_000).map(|i| format!("[{}]", i % 10)).collect();
    let items = items.join(",");
    let pad = vec!["0"; (65_000 - items.len()) / 2].join(",");
    let body = doc(&format!("{{\"items\":[{items}],\"pad\":[{pad}],\"n\":1,\"m\":2}}"));
    let Value::Text(t) = &body else { unreachable!() };
    assert!(t.len() > 60_000 && t.len() <= json::DOC_MAX_BYTES, "{}", t.len());
    let started = Instant::now();
    assert_eq!(app.act("ingest", &[body], None), Ok(vec![]));
    let took = started.elapsed();
    eprintln!("ingest: 10000 elements in {} ms", took.as_millis());
    assert!(took < bound(), "{took:?}");
    for k in [0, 7, 9_999] {
        let v = app.view_at("sink_at", &[Value::Int(k)], None, None).unwrap().rows;
        assert_eq!(v, [[Value::Int(k % 10 + 3)]], "{k}");
    }
}
