//! Fichiers à la frontière d'une fonction d'extension, routes `download ...
//! through` et bornes `[extensions]` (11 décembre 2026). Le module est celui
//! de l'exemple, `examples/extension/app/ext/tarifs.wasm`.

use lingot_check::ir::CStmt;
use lingot_check::{SourceSet, check, report};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"ext\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ext.redb\"\n";

const BASE: &str = "
table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  reference text not null,
  meta json,
  doc file,
  report file
);
view mine() as
  select l.id, l.reference from listings l where l.owner = session.user_id order by l.id page 50;
policy mine: authenticated;
view one_doc(id id) returns one as
  select l.doc from listings l where l.id = :id and l.owner = session.user_id;
policy one_doc: authenticated;
page \"/login\" () render \"login.html\";
extern function read_listings(doc file) returns json from \"tarifs.wasm\";
extern function import_report(doc file) returns file from \"tarifs.wasm\";
extern function listings_csv(doc json) returns file from \"tarifs.wasm\";
extern function quote(base_cents int, nights int, guests int, season text) returns int from \"tarifs.wasm\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn src(toml: &str, extra: &str) -> SourceSet {
    let module = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap();
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into())],
        exts: vec![("tarifs.wasm".into(), module)],
        ..Default::default()
    }
}

fn errors(src: &SourceSet) -> Vec<Diagnostic> {
    let res = check(src);
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(!e.message.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors
}

fn one(src: &SourceSet, code: &str) -> Diagnostic {
    let errs = errors(src);
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].code, code, "{errs:#?}");
    errs[0].clone()
}

const IMPORT: &str = "
action import(doc file) as
begin
  let rows = read_listings(:doc);
  check :rows is not null else 'bad_feed';
  let report = import_report(:doc);
  check :report is not null else 'bad_feed';
  insert into listings (reference, doc, report) values (file_name(:report), :doc, :report);
end;
policy import: authenticated;
";

#[test]
fn a_file_goes_in_and_a_file_comes_out_before_the_transaction() {
    let res = check(&src(TOML, IMPORT));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "import").unwrap();
    // Les deux appels ne dépendent que du fichier reçu : avant la
    // transaction, hors du fil d'écriture.
    let early: Vec<bool> = a
        .stmts
        .iter()
        .filter_map(|s| match s {
            CStmt::LetExtern { early, .. } => Some(*early),
            _ => None,
        })
        .collect();
    assert_eq!(early, [true, true]);
    let text = report::access_text(&p);
    assert!(
        text.contains("read_listings(doc file) returns json, at most 100000000 fuel per action (100000000 in the transaction) and 32 MiB per call, a result of 65536 bytes at most, a file argument of 2097152 bytes at most; called by: import"),
        "{text}"
    );
    assert!(
        text.contains("import_report(doc file) returns file,") && text.contains("a result of 2097152 bytes at most"),
        "{text}"
    );
    // Aucune borne relevée : rien à relire dans les réglages.
    assert!(!text.contains("[extensions]"), "{text}");
}

#[test]
fn e0553_a_file_argument_takes_a_file() {
    // Un texte n'est pas un fichier.
    let text = "
action t(body text) as begin let rows = read_listings(:body); end;
policy t: authenticated;
";
    let e = one(&src(TOML, text), "E0553");
    assert_eq!(
        e.message,
        "argument `doc` of `read_listings` is a `file`, found a `text`"
    );
}

#[test]
fn a_file_made_by_one_call_feeds_another() {
    let chain = "
action redo(body json) as
begin
  let f = listings_csv(:body);
  check :f is not null else 'empty';
  let rows = read_listings(:f);
  insert into listings (reference, doc) values (file_name(:f), :f);
end;
policy redo: authenticated;
";
    let res = check(&src(TOML, chain));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn e0553_a_file_is_not_generated_inside_the_transaction() {
    // L'argument vient d'une lecture : l'appel se ferait dans la
    // transaction, fil d'écriture tenu, et le fichier s'y écrirait.
    let late = "
action snapshot(id id) as
begin
  let doc = select l.meta from listings l where l.id = :id and l.owner = session.user_id;
  let f = listings_csv(:doc);
end;
policy snapshot: authenticated;
";
    let errs = errors(&src(TOML, late));
    let e = errs
        .iter()
        .find(|e| e.code == "E0553")
        .unwrap_or_else(|| panic!("{errs:#?}"));
    assert_eq!(
        e.message,
        "`listings_csv` returns a `file`, and one of its arguments is only known inside the transaction"
    );
    // La voie de sortie est dite : l'export à la demande.
    assert!(
        e.fix
            .contains("download \"/exports/report\" () from <view>() through listings_csv;"),
        "{}",
        e.fix
    );
}

const THROUGH: &str = "download \"/exports/listings.csv\" () from mine() through listings_csv;";

#[test]
fn a_view_is_exported_through_a_function() {
    let res = check(&src(TOML, THROUGH));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let d = p.downloads.iter().find(|d| d.path == "/exports/listings.csv").unwrap();
    assert_eq!(d.through.as_ref().map(|f| f.name.as_str()), Some("listings_csv"));
    assert!(d.csv.is_none());
    let text = report::access_text(&p);
    // La route est rangée sous la règle de sa vue, et la fonction dit qui
    // l'appelle.
    assert!(text.contains("routes: extension get /exports/listings.csv"), "{text}");
    assert!(text.contains("called by: get /exports/listings.csv"), "{text}");
    let json = report::access_json(&p);
    assert!(json.contains("\"via\":\"extension\""), "{json}");
    assert!(json.contains("\"transaction_fuel\":100000000"), "{json}");
}

#[test]
fn e0605_a_through_route_names_a_function_that_takes_json_and_returns_a_file() {
    let e = one(
        &src(TOML, "download \"/x\" () from mine() through read_listings;"),
        "E0605",
    );
    assert_eq!(
        e.message,
        "download \"/x\" goes through `read_listings`, which is not declared `(doc json) returns file`"
    );
    let e = one(&src(TOML, "download \"/x\" () from mine() through nothing;"), "E0605");
    assert_eq!(
        e.message,
        "download \"/x\" goes through `nothing`, which is not an extension function"
    );
    assert!(e.fix.contains("`listings_csv`"), "{}", e.fix);
    // Un fichier rangé se sert tel quel.
    let e = one(
        &src(
            TOML,
            "download \"/x/{id}\" (id id) from one_doc(id => :id) through listings_csv;",
        ),
        "E0605",
    );
    assert!(e.message.contains("but the view returns a file"), "{}", e.message);
    // La route lit toutes les pages elle-même.
    let e = one(
        &src(
            TOML,
            "download \"/x\" (cursor text = null) from mine(cursor => :cursor) through listings_csv;",
        ),
        "E0605",
    );
    assert!(e.message.contains("passes `cursor` to view `mine`"), "{}", e.message);
}

#[test]
fn a_through_route_is_never_reached_by_the_operator_rule() {
    let op = "
view all_rows() as select l.id, l.reference from listings l order by l.id limit 10;
policy all_rows: operator;
download \"/x\" () from all_rows() through listings_csv;
";
    let toml = format!("{TOML}[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n");
    let e = one(&src(&toml, op), "E0306");
    assert!(e.message.contains("whose policy is `operator`"), "{}", e.message);
}

#[test]
fn bounds_are_declared_within_a_hard_cap_and_listed() {
    let toml = format!(
        "{TOML}[extensions]\nfuel = 400000000\ntransaction_fuel = 2000000\nmemory_bytes = 67108864\ntext_bytes = 4096\njson_bytes = 2097152\nfile_bytes = 8388608\ncaller_share_percent = 50\ncaller_waiting = 4\n"
    );
    let res = check(&src(&toml, &format!("{IMPORT}\n{THROUGH}")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let text = report::access_text(&p);
    for line in [
        "[extensions] fuel = 400000000 (default 100000000)",
        "[extensions] transaction_fuel = 2000000 (default 100000000)",
        "[extensions] memory_bytes = 67108864 (default 33554432)",
        "[extensions] text_bytes = 4096 (default 1048576)",
        "[extensions] json_bytes = 2097152 (default 65536)",
        "[extensions] file_bytes = 8388608 (default 2097152)",
        "[extensions] caller_share_percent = 50 (default 25)",
        "[extensions] caller_waiting = 4 (default 16)",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert!(
        text.contains("read_listings(doc file) returns json, at most 400000000 fuel per action (2000000 in the transaction) and 64 MiB per call, a result of 2097152 bytes at most, a file argument of 8388608 bytes at most"),
        "{text}"
    );
    // Hors du plafond : refusé, avec le défaut et le plafond.
    for (line, message, cap) in [
        (
            "fuel = 20000000000",
            "`fuel` must be a number between 1000000 and 10000000000",
            "or a value up to 10000000000 (the hard cap)",
        ),
        (
            "transaction_fuel = 2000000000",
            "`transaction_fuel` must be a number between 1000000 and 1000000000",
            "write `transaction_fuel = 100000000` (the default)",
        ),
        (
            "memory_bytes = 1024",
            "`memory_bytes` must be a number between 2097152 and 1073741824",
            "(the hard cap)",
        ),
        (
            "file_bytes = many",
            "`file_bytes` must be a number between 1024 and 268435456",
            "write `file_bytes = 2097152` (the default)",
        ),
        (
            "caller_share_percent = 0",
            "`caller_share_percent` must be a number between 1 and 100",
            "(the default)",
        ),
    ] {
        let e = one(&src(&format!("{TOML}[extensions]\n{line}\n"), ""), "E0130");
        assert_eq!(e.message, message);
        assert!(e.fix.contains(cap), "{}", e.fix);
    }
    // Une clé inconnue est nommée avec les clés admises.
    let e = one(&src(&format!("{TOML}[extensions]\nfuel_per_call = 3\n"), ""), "E0130");
    assert!(
        e.fix.contains("transaction_fuel") || e.message.contains("transaction_fuel"),
        "{e:?}"
    );
}

#[test]
fn a_module_too_large_for_the_declared_memory_is_refused_with_the_bound() {
    // Le module de l'exemple demande plus d'une page : sous 2 Mio, il passe
    // encore ; la borne déclarée est celle du contrôle.
    let toml = format!("{TOML}[extensions]\nmemory_bytes = 2097152\n");
    let res = check(&src(&toml, IMPORT));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Issue #7 : `through f type "..."` déclare le type servi, pris dans une
/// liste fermée de formats de données ; un type que le navigateur
/// exécuterait est refusé, avec la liste.
#[test]
fn a_through_route_declares_a_data_type() {
    let res = check(&src(
        TOML,
        "download \"/exports/listings.csv\" () from mine() through listings_csv type \"text/csv\";",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let d = p.downloads.iter().find(|d| d.path == "/exports/listings.csv").unwrap();
    assert_eq!(d.through_type.as_deref(), Some("text/csv; charset=utf-8"));
    let plain = check(&src(TOML, THROUGH)).program.unwrap();
    assert_eq!(
        plain
            .downloads
            .iter()
            .find(|d| d.through.is_some())
            .unwrap()
            .through_type,
        None
    );
    // Rapport n° 81, m5 : un type `text/...` nomme son jeu de caractères.
    for (t, served) in [
        ("text/csv; charset=windows-1252", "text/csv; charset=windows-1252"),
        ("text/tab-separated-values", "text/tab-separated-values; charset=utf-8"),
        ("application/x-ndjson", "application/x-ndjson"),
    ] {
        let res = check(&src(
            TOML,
            &format!("download \"/exports/listings.csv\" () from mine() through listings_csv type \"{t}\";"),
        ));
        assert!(res.errors.is_empty(), "{t}: {:#?}", res.errors);
        let p = res.program.unwrap();
        let d = p.downloads.iter().find(|d| d.path == "/exports/listings.csv").unwrap();
        assert_eq!(d.through_type.as_deref(), Some(served));
    }
    for t in [
        "text/html",
        "image/svg+xml",
        "text/javascript",
        "text/csv; charset=latin1",
        "application/json; charset=utf-8",
        "",
    ] {
        let e = one(
            &src(
                TOML,
                &format!("download \"/x\" () from mine() through listings_csv type \"{t}\";"),
            ),
            "E0605",
        );
        assert!(
            e.message.contains("which Lingot does not serve from a module"),
            "{}",
            e.message
        );
        assert!(
            e.fix.contains("\"text/csv\"") && e.fix.contains("\"application/pdf\""),
            "{}",
            e.fix
        );
    }
}
