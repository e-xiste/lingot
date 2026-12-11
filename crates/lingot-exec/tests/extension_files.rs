//! Fichiers et bornes déclarées des fonctions d'extension, à l'exécution
//! (11 décembre 2026), sur l'application d'exemple et sur une application
//! d'essai qui relève `json_bytes`.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_store::Store;
use lingot_store::value::FileValue;

fn example(name: &str) -> (App, u64) {
    let res = lingot_check::check_dir(&root().join("examples/extension/app")).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@example.com");
    (app, user)
}

fn file(name: &str, content: &[u8]) -> Value {
    Value::File(Box::new(FileValue::received(name, content)))
}

fn objects(store: &Store) -> usize {
    let mut n = 0;
    store
        .objects()
        .list(&mut |_, _| {
            n += 1;
            true
        })
        .unwrap();
    n
}

const FEED: &[u8] = b"reference;title;price;season\nP-1;Mas;100,00;high\nP-2;Studio;abc;mid\n";

/// Sans préparation (une action planifiée, la suite d'un effet) : les appels
/// se font sur place, et le fichier produit est rangé par la transaction.
#[test]
fn a_sent_file_is_read_and_a_generated_one_is_stored_in_place() {
    let (app, user) = example("extf-inplace");
    app.act("import_file", &[file("partner.csv", FEED)], Some(user))
        .unwrap();
    let rows = app.view("my_listings", &[], user).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1..3], [text("P-1"), text("Mas")]);
    let imports = app.view("my_imports", &[], user).unwrap();
    assert_eq!(imports.len(), 1);
    assert_eq!(
        imports[0][1..4],
        [text("partner.csv"), Value::Int(FEED.len() as i64), Value::Int(1)]
    );
    // Le fichier reçu et le compte rendu : deux objets.
    assert_eq!(objects(&app.store), 2);
    let Value::Id(id) = imports[0][0] else { panic!() };
    let report = app.view("import_report_file", &[Value::Id(id)], user).unwrap();
    let Value::File(f) = &report[0][0] else {
        panic!("{report:?}")
    };
    assert_eq!(&*f.name, "import-report.txt");
    assert_eq!(f.size, 62);
    assert!(f.blob != 0 && f.content.is_none());

    // Une action défaite ne laisse ni ligne ni objet.
    let before = app.fingerprint();
    let err = app
        .act("import_file", &[file("x.csv", b"a;b\n1;2\n")], Some(user))
        .unwrap_err();
    assert_eq!(err, failed("bad_feed"));
    assert_eq!(app.fingerprint(), before);
    assert_eq!(objects(&app.store), 2);
}

#[test]
fn a_file_argument_over_the_declared_size_is_too_costly() {
    let (app, user) = example("extf-size");
    // `[extensions] file_bytes` : 2 Mio par défaut.
    let big = vec![b'x'; (2 << 20) + 1];
    let err = app
        .act("import_file", &[file("big.csv", &big)], Some(user))
        .unwrap_err();
    assert_eq!(err, failed("too_costly"));
    assert_eq!(objects(&app.store), 0);
}

const WIDE: &str = "
table feeds (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc json not null
);
table lines (id id primary key, reference text not null);
extern function parse_feed(csv text) returns json from \"tarifs.wasm\";
view my_feeds() as
  select f.id from feeds f where f.owner = session.user_id order by f.id limit 10;
action keep_feed(csv text) as
begin
  let rows = parse_feed(:csv);
  check :rows is not null else 'bad_feed';
  insert into feeds (doc) values (:rows);
end;
action count_feed(csv text) as
begin
  let rows = parse_feed(:csv);
  check :rows is not null else 'bad_feed';
  let n = insert into lines (reference)
    select coalesce(json_text(e.value, '/reference'), '') from json_each(:rows, '') e;
  return :n as n;
end;
policy my_feeds: authenticated;
policy keep_feed: authenticated;
policy count_feed: authenticated;
page \"/login\" () render \"login.html\";
";

fn wide(name: &str, bounds: &str) -> (App, u64) {
    let dir = tmp(name).join("app");
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::copy(
        root().join("examples/extension/app/ext/tarifs.wasm"),
        dir.join("ext/tarifs.wasm"),
    )
    .unwrap();
    std::fs::write(
        dir.join("lingot.toml"),
        format!(
            "name = \"wide\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/w.redb\"\n{bounds}"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("app.lingot"), WIDE).unwrap();
    std::fs::write(
        dir.join("templates/login.html"),
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    )
    .unwrap();
    let res = lingot_check::check_dir(&dir).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@example.com");
    (app, user)
}

fn feed(lines: usize) -> String {
    let mut csv = String::from("reference,title,price,season\n");
    for i in 0..lines {
        csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
    }
    csv
}

/// Par défaut, un résultat `json` tient dans un document : 65 536 octets.
#[test]
fn a_json_result_is_bounded_by_default() {
    let (app, user) = wide("extf-json-default", "");
    assert_eq!(
        app.act("count_feed", &[text(&feed(100))], Some(user)).unwrap(),
        vec![Value::Int(100)]
    );
    // 1 000 lignes : environ 87 Kio de JSON.
    let err = app.act("count_feed", &[text(&feed(1_000))], Some(user)).unwrap_err();
    // Une borne relevable (`json_bytes`) : `too_costly` (rapport n° 63, m4 ;
    // avant : `extension_failed`).
    assert_eq!(err, failed("too_costly"));
}

/// `json_bytes` relevé : le résultat large se parcourt par `json_each`,
/// mais une colonne `json` garde sa taille de document.
#[test]
fn a_wide_json_result_is_read_but_not_stored() {
    let (app, user) = wide("extf-json-wide", "[extensions]\njson_bytes = 2097152\n");
    assert_eq!(
        app.act("count_feed", &[text(&feed(1_000))], Some(user)).unwrap(),
        vec![Value::Int(1_000)]
    );
    app.act("keep_feed", &[text(&feed(100))], Some(user)).unwrap();
    let before = app.fingerprint();
    let err = app.act("keep_feed", &[text(&feed(1_000))], Some(user)).unwrap_err();
    assert_eq!(err, failed("too_costly"));
    assert_eq!(app.fingerprint(), before);
    assert_eq!(app.view("my_feeds", &[], user).unwrap().len(), 1);
}

/// `transaction_fuel` : ce qu'un appel fait dans la transaction peut
/// dépenser, fil d'écriture tenu. Sous la borne, l'appel est arrêté.
#[test]
fn the_transaction_fuel_bounds_a_call_made_in_place() {
    // Sans préparation, tout appel se fait dans la transaction.
    let (app, user) = wide(
        "extf-txfuel",
        "[extensions]\njson_bytes = 2097152\ntransaction_fuel = 1000000\n",
    );
    assert_eq!(
        app.act("count_feed", &[text(&feed(2))], Some(user)).unwrap(),
        vec![Value::Int(2)]
    );
    let err = app.act("count_feed", &[text(&feed(1_000))], Some(user)).unwrap_err();
    assert_eq!(err, failed("too_costly"));
}
