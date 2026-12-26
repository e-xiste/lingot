//! Fonctions d'extension (`extern function`, prototype du 10 décembre 2026) :
//! la déclaration est contrôlée contre le module, l'appel n'a qu'une place.
//! Le module est celui de l'exemple, `examples/extension/app/ext/tarifs.wasm`.

use lingot_check::ir::CStmt;
use lingot_check::{SourceSet, check, report};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"ext\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ext.redb\"\n";

const BASE: &str = "
table quotes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  total int not null
);
view my_quotes() as
  select q.id, q.total from quotes q where q.owner = session.user_id order by q.id limit 100;
policy my_quotes: authenticated;
page \"/login\" () render \"login.html\";
";

const QUOTE: &str =
    "extern function quote(base_cents int, nights int, guests int, season text) returns int from \"tarifs.wasm\";";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn tarifs() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap()
}

fn app(extra: &str, exts: Vec<(String, Vec<u8>)>) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into())],
        exts,
        ..Default::default()
    }
}

fn with_module(extra: &str) -> SourceSet {
    app(extra, vec![("tarifs.wasm".into(), tarifs())])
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

/// Section d'un module écrit à la main : identifiant, taille, contenu.
fn section(id: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![id, body.len() as u8];
    out.extend_from_slice(body);
    out
}

const CALL: &str = "
action price(base int, nights int, guests int, season text) as
begin
  let total = quote(:base, :nights, :guests, :season);
  insert into quotes (total) values (:total);
  return :total as total;
end;
policy price: authenticated;
";

#[test]
fn a_declared_function_is_called_from_an_action() {
    let res = check(&with_module(&format!("{QUOTE}\n{CALL}")));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(p.externs.len(), 1);
    assert_eq!(p.externs[0].module_name, "tarifs.wasm");
    let a = p.actions.iter().find(|a| a.name == "price").unwrap();
    assert!(matches!(&a.stmts[0], CStmt::LetExtern { func, args, .. } if func.name == "quote" && args.len() == 4));
    // L'action peut rendre les deux codes de l'appel.
    assert!(a.error_codes.iter().any(|c| c == "too_costly"));
    assert!(a.error_codes.iter().any(|c| c == "extension_failed"));
}

#[test]
fn the_review_report_shows_where_the_application_leaves_the_verified_source() {
    let p = check(&with_module(&format!("{QUOTE}\n{CALL}"))).program.unwrap();
    let text = report::access_text(&p);
    assert!(
        text.contains("extension modules (code outside the verified source; sandboxed"),
        "{text}"
    );
    assert!(text.contains("  ext/tarifs.wasm: "), "{text}");
    assert!(
        text.contains(&format!("sha256 {}", p.externs[0].module.sha256_hex())),
        "{text}"
    );
    assert!(
        text.contains("    quote(base_cents int, nights int, guests int, season text) returns int, at most"),
        "{text}"
    );
    assert!(text.contains("called by: price"), "{text}");
    assert!(
        text.contains("  extension: quote from ext/tarifs.wasm (code outside the verified source, sandboxed)"),
        "{text}"
    );
    let json = report::access_json(&p);
    assert!(
        json.contains("\"extensions\":[\"quote from ext/tarifs.wasm\"]"),
        "{json}"
    );
    assert!(
        json.contains("\"kind\":\"extension\",\"module\":\"ext/tarifs.wasm\""),
        "{json}"
    );
    let explain = report::explain_text(&report::explain_action(&p, "price").unwrap());
    assert!(
        explain.contains(
            "Let total = quote(:base, :nights, :guests, :season) in ext/tarifs.wasm, before the transaction (arguments from the input only)"
        ),
        "{explain}"
    );
    // Une application sans extension ne voit rien changer.
    let plain = check(&app("", Vec::new())).program.unwrap();
    assert!(!report::access_text(&plain).contains("extension"));
    assert!(!report::access_json(&plain).contains("extension"));
}

#[test]
fn e0550_a_missing_module_says_how_to_build_it() {
    let e = one(&app(QUOTE, Vec::new()), "E0550");
    assert_eq!(e.message, "extension module `ext/tarifs.wasm` does not exist");
    assert!(
        e.fix.contains("cargo build --release --target wasm32-unknown-unknown"),
        "{}",
        e.fix
    );
    // Avec d'autres modules présents, la correction les nomme.
    let e = one(&app(QUOTE, vec![("prix.wasm".into(), tarifs())]), "E0550");
    assert!(e.fix.contains("`prix.wasm`"), "{}", e.fix);
}

#[test]
fn e0550_a_module_name_is_never_a_path() {
    for name in ["../tarifs.wasm", "ext/tarifs.wasm", "tarifs", "Tarifs.wasm", ".wasm"] {
        let src = with_module(&QUOTE.replace("tarifs.wasm", name));
        let e = one(&src, "E0550");
        assert!(e.message.contains("is not an extension module name"), "{}", e.message);
    }
}

#[test]
fn e0550_a_module_is_valid_and_imports_nothing() {
    let e = one(&app(QUOTE, vec![("tarifs.wasm".into(), b"not wasm".to_vec())]), "E0550");
    assert!(e.message.contains("is not a valid WebAssembly module"), "{}", e.message);
    // (type (func)) (import "env" "now" (func (type 0)))
    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    wasm.extend(section(1, &[1, 0x60, 0, 0]));
    wasm.extend(section(2, &[1, 3, b'e', b'n', b'v', 3, b'n', b'o', b'w', 0, 0]));
    let e = one(&app(QUOTE, vec![("tarifs.wasm".into(), wasm)]), "E0550");
    assert!(
        e.message
            .contains("imports `env.now`: a module has no clock, no randomness, no file and no network"),
        "{}",
        e.message
    );
    assert!(e.fix.contains("an outside call is an `effect`"), "{}", e.fix);
}

#[test]
fn e0550_is_reported_once_per_module() {
    let two = format!("{QUOTE}\nextern function parse_feed(csv text) returns json from \"tarifs.wasm\";");
    one(&app(&two, Vec::new()), "E0550");
}

#[test]
fn e0551_the_function_is_exported_with_the_declared_types() {
    let e = one(&with_module(&QUOTE.replace("quote(", "quota(")), "E0551");
    assert_eq!(e.message, "module `ext/tarifs.wasm` exports no function `quota`");
    assert!(
        e.fix.contains(
            "(`import_report`, `listings_csv`, `parse_feed`, `quote`, `read_listings`, `stress`, `week_label`)"
        ),
        "{}",
        e.fix
    );
    assert!(
        e.fix.contains(
            "pub extern \"C\" fn quota(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64"
        ),
        "{}",
        e.fix
    );
    let e = one(
        &with_module("extern function quote(base_cents int, nights int) returns bool from \"tarifs.wasm\";"),
        "E0551",
    );
    assert_eq!(
        e.message,
        "module `ext/tarifs.wasm` exports `quote` as `(i64, i64, i64, i32, i32) -> (i64)`, and the declaration needs `(i64, i64) -> (i32)`"
    );
}

#[test]
fn e0552_only_plain_values_cross_the_boundary() {
    for (decl, what) in [
        (
            "extern function quote(listing id) returns int from \"tarifs.wasm\";",
            "is a `id`",
        ),
        (
            "extern function quote(at timestamp) returns int from \"tarifs.wasm\";",
            "is a `timestamp`",
        ),
        // 11 décembre 2026 : `file` traverse la frontière (argument et
        // résultat) ; une date, non.
        (
            "extern function quote(day date) returns int from \"tarifs.wasm\";",
            "is a `date`",
        ),
        (
            "extern function quote(n int) returns id from \"tarifs.wasm\";",
            "returns a `id`",
        ),
        (
            "extern function quote(n int = 2) returns int from \"tarifs.wasm\";",
            "has a default value",
        ),
    ] {
        let e = one(&with_module(decl), "E0552");
        assert!(e.message.contains(what), "{decl}: {}", e.message);
    }
}

#[test]
fn e0553_a_call_is_the_whole_value_of_a_let_in_an_action() {
    // Dans une vue, hors de sa projection (13 décembre 2026 : la projection
    // l'admet, voir `extern_views.rs`) : une fois par ligne lue, refusé.
    let view = format!(
        "{QUOTE}\nview priced() as select q.id from quotes q where q.owner = session.user_id and quote(q.total, 1, 1, 'mid') > 0 limit 10;\npolicy priced: authenticated;"
    );
    let e = one(&with_module(&view), "E0553");
    // 26 décembre 2026 : le message nomme aussi la condition d'un `check` de
    // vue, troisième place admise (changement de règle).
    assert!(
        e.message.contains(
            "is called as the whole value of a `let` in an action, as a whole selected column of a view, or in the condition of a view's `check`"
        ),
        "{}",
        e.message
    );
    assert!(e.fix.contains("let v = quote(...);"), "{}", e.fix);
    // Dans une autre expression, dans un `check`, dans un `values`.
    for body in [
        "let t = quote(:base, 1, 1, 'mid') + 1;",
        "check quote(:base, 1, 1, 'mid') > 0 else 'no';",
        "insert into quotes (total) values (quote(:base, 1, 1, 'mid'));",
    ] {
        let src = format!("{QUOTE}\naction a(base int) as begin {body} end;\npolicy a: authenticated;");
        one(&with_module(&src), "E0553");
    }
}

#[test]
fn e0553_arguments_have_the_declared_count_and_types() {
    let wrap = |call: &str| {
        format!("{QUOTE}\naction a(base int, season text) as begin let t = {call}; end;\npolicy a: authenticated;")
    };
    let e = one(&with_module(&wrap("quote(:base, 1)")), "E0553");
    assert_eq!(e.message, "extension function `quote` takes 4 arguments, found 2");
    assert!(
        e.fix
            .contains("let t = quote(<base_cents int>, <nights int>, <guests int>, <season text>);"),
        "{}",
        e.fix
    );
    let e = one(&with_module(&wrap("quote(:base, 1, 1, :base)")), "E0553");
    assert_eq!(e.message, "argument `season` of `quote` is a `text`, found a `int`");
    let e = one(&with_module(&wrap("quote(:season, 1, 1, :season)")), "E0553");
    assert_eq!(e.message, "argument `base_cents` of `quote` is a `int`, found a `text`");
}

#[test]
fn names_are_shared_with_functions_and_builtins() {
    let dup = format!("{QUOTE}\n{QUOTE}");
    one(&with_module(&dup), "E0207");
    let both = format!("function quote(n int) as :n + 1;\n{QUOTE}");
    one(&with_module(&both), "E0207");
    one(
        &with_module("extern function length(t text) returns int from \"tarifs.wasm\";"),
        "E0207",
    );
}

#[test]
fn an_extern_function_has_no_body_in_the_source() {
    let e = one(&with_module("extern function quote(n int) as :n + 1;"), "E0101");
    assert!(e.fix.contains("its code is in the module"), "{}", e.fix);
}

#[test]
fn the_result_of_a_number_is_null_only_when_an_argument_can_be() {
    // `:total` n'est pas nul quand aucun argument ne l'est : il entre dans
    // une colonne `not null`. Un `json` rendu peut toujours être `null`.
    let p = check(&with_module(&format!("{QUOTE}\n{CALL}"))).program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "price").unwrap();
    assert!(!a.lets[0].nullable);
    let feed = "extern function parse_feed(csv text) returns json from \"tarifs.wasm\";
action imp(csv text) as begin let doc = parse_feed(:csv); check :doc is not null else 'bad_feed'; end;
policy imp: authenticated;";
    let res = check(&with_module(feed));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert!(p.actions.iter().find(|a| a.name == "imp").unwrap().lets[0].nullable);
}

/// Cas (ii) sur le papier : le flux arrive par un effet HTTP planifié ; sa
/// suite `then` le passe au module, puis l'insère. Tout compile aujourd'hui.
#[test]
fn a_feed_fetched_by_an_effect_is_parsed_by_the_module() {
    let src = "
table offers (
  id id primary key,
  reference text not null,
  title text not null,
  base_cents int not null,
  unique (reference)
);
extern function parse_feed(csv text) returns json from \"tarifs.wasm\";
effect fetch_feed() as
  get \"https://partner.example/feed.csv\"
  then feed_received(body => response.body);
action pull() as begin perform fetch_feed(); end;
policy pull: operator;
schedule pull every interval '1 hour';
action feed_received(body text = null) as
begin
  let doc = parse_feed(:body);
  check :doc is not null else 'bad_feed';
  insert into offers (reference, title, base_cents)
    select coalesce(json_text(e.value, '/reference'), ''),
           coalesce(json_text(e.value, '/title'), ''),
           coalesce(json_int(e.value, '/base_cents'), 0)
    from json_each(:doc, '') e
    on conflict (reference) do update set title = excluded.title, base_cents = excluded.base_cents;
end;
policy feed_received: operator;
";
    let mut set = with_module(src);
    set.toml = Some(format!(
        "{TOML}[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n"
    ));
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let text = report::access_text(&res.program.unwrap());
    assert!(text.contains("called by: feed_received"), "{text}");
}

/// Livraison (10 décembre 2026) : un appel dont les arguments ne dépendent
/// que de l'entrée de l'action se fait avant la transaction ; un argument qui
/// vient d'une lecture, ou de l'horloge, garde l'appel dans la transaction.
#[test]
fn a_call_fed_by_the_input_alone_runs_before_the_transaction() {
    let src = format!(
        "{QUOTE}
action mixed(base int, nights int, season text) as
begin
  check :nights > 0 else 'no_night';
  let a = quote(:base * 2, :nights, 2, lower(:season));
  let b = quote(:a, :nights, 2, 'mid');
  let stored = select q.total from quotes q where q.owner = session.user_id and q.id = session.user_id;
  let c = quote(coalesce(:stored, 0), :nights, 2, 'mid');
  let d = quote(:c, 1, 2, 'mid');
  let e = quote(extract(epoch from now()), 1, 2, 'mid');
  let f = quote(:base, 1, 2, 'low');
  insert into quotes (total) values (:a + :b + :c + :d + :e + :f);
end;
policy mixed: authenticated;"
    );
    let res = check(&with_module(&src));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "mixed").unwrap();
    let early: Vec<bool> = a
        .stmts
        .iter()
        .filter_map(|s| match s {
            CStmt::LetExtern { early, .. } => Some(*early),
            _ => None,
        })
        .collect();
    // a : entrée seule. b : résultat d'un appel fait avant. c : une lecture.
    // d : résultat d'un appel fait dans la transaction. e : l'horloge.
    // f : entrée seule, même après des appels tardifs.
    assert_eq!(early, [true, true, false, false, false, true]);
    let explain = report::explain_text(&report::explain_action(&p, "mixed").unwrap());
    assert_eq!(
        explain
            .matches("before the transaction (arguments from the input only)")
            .count(),
        3,
        "{explain}"
    );
    assert_eq!(
        explain
            .matches("in the transaction (an argument comes from a read; holds the write thread)")
            .count(),
        3,
        "{explain}"
    );
}

/// `lingot check` enregistre l'empreinte de chaque module ; `lingot serve`
/// refuse un module qui n'est pas celui-là (E0554).
#[test]
fn e0554_a_module_changed_since_the_check_is_not_served() {
    let p = check(&with_module(&format!("{QUOTE}\n{CALL}"))).program.unwrap();
    let lock = lingot_check::ext::lock_text(&p);
    let sha = p.externs[0].module.sha256_hex();
    assert_eq!(lock, format!("{sha}  tarifs.wasm\n"));
    assert!(lingot_check::ext::lock_errors(&p, Some(&lock)).is_empty());

    // Le module altéré après la vérification : une section personnalisée
    // de plus, toujours valide, autre empreinte.
    let mut altered = tarifs();
    altered.extend([0, 2, 1, b'x']);
    let p2 = check(&app(&format!("{QUOTE}\n{CALL}"), vec![("tarifs.wasm".into(), altered)]))
        .program
        .unwrap();
    for (lock, said) in [
        (Some(lock.as_str()), "is not the one `lingot check` recorded"),
        (None, "no fingerprint is recorded"),
        (Some("garbage\n"), "no fingerprint is recorded"),
    ] {
        let errs = lingot_check::ext::lock_errors(&p2, lock);
        assert_eq!(errs.len(), 1, "{errs:#?}");
        let e = &errs[0];
        assert_eq!(e.code, "E0554");
        assert_eq!(e.file, "app.lingot");
        assert!(e.line > 0 && e.column > 0, "{e:?}");
        assert!(
            e.message.contains("ext/tarifs.wasm") && e.message.contains(said),
            "{e:?}"
        );
        assert!(e.message.contains(&p2.externs[0].module.sha256_hex()), "{e:?}");
        assert!(
            e.fix.contains("lingot check") && e.fix.contains("ext/modules.lock"),
            "{e:?}"
        );
    }
    // Sans extension : pas de fichier, pas d'erreur.
    let plain = check(&app("", Vec::new())).program.unwrap();
    assert_eq!(lingot_check::ext::lock_text(&plain), "");
    assert!(lingot_check::ext::lock_errors(&plain, None).is_empty());
}

/// Rapport n° 61, m2 : un module refusé donnait en plus, à chaque appel,
/// « unknown function or predicate » avec la liste des fonctions intégrées.
/// Une cause, une erreur ; la variable du `let` reste connue.
#[test]
fn r61_a_refused_module_is_reported_once_not_at_each_call() {
    let src = format!("{QUOTE}\n{CALL}");
    let e = one(&app(&src, Vec::new()), "E0550");
    assert_eq!(e.message, "extension module `ext/tarifs.wasm` does not exist");
    let e = one(&app(&src, vec![("tarifs.wasm".into(), b"not wasm".to_vec())]), "E0550");
    assert!(e.message.contains("is not a valid WebAssembly module"), "{}", e.message);
    // Un appel mal placé reste signalé pour ce qu'il est.
    let misplaced = format!(
        "{QUOTE}\naction p(base int) as begin insert into quotes (total) values (quote(:base, 1, 1, 'low')); end;\npolicy p: authenticated;"
    );
    let errs = errors(&app(&misplaced, Vec::new()));
    let codes: Vec<&str> = errs.iter().map(|e| e.code).collect();
    assert_eq!(codes, ["E0550", "E0553"], "{errs:#?}");
}

/// Rapport n° 61, m1 : un lien symbolique dans `ext/` était dit « absent »,
/// avec pour correction de reconstruire un module qui existe.
#[test]
fn r61_a_symbolic_link_in_ext_is_named_as_such() {
    let dir = std::env::temp_dir().join(format!("lingot-check-r61-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), format!("{BASE}\n{QUOTE}\n{CALL}")).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::write(dir.join("built.wasm"), tarifs()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("built.wasm"), dir.join("ext/tarifs.wasm")).unwrap();
    let src = SourceSet::load(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    if cfg!(unix) {
        let e = one(&src, "E0550");
        assert_eq!(
            e.message,
            "extension module `ext/tarifs.wasm` is a symbolic link or a special file, which is not read"
        );
        assert!(
            e.fix
                .starts_with("copy the built file itself: `cp --remove-destination"),
            "{}",
            e.fix
        );
    }
}

/// Rapport n° 61, m3 et M2 : un module qu'aucun appel ne peut exécuter
/// (mémoire ou tables déclarées au-delà des bornes) passait `lingot check`.
#[test]
fn r61_a_module_no_call_can_run_is_refused_by_check() {
    let exports = [
        2, 6, b'm', b'e', b'm', b'o', b'r', b'y', 2, 0, 5, b'q', b'u', b'o', b't', b'e', 0, 0,
    ];
    let build = |tables: Option<&[u8]>, mem: &[u8]| {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        // (i64, i64, i64, i32, i32) -> i64, comme `quote`.
        wasm.extend(section(1, &[1, 0x60, 5, 0x7e, 0x7e, 0x7e, 0x7f, 0x7f, 1, 0x7e]));
        wasm.extend(section(3, &[1, 0]));
        if let Some(t) = tables {
            wasm.extend(section(4, t));
        }
        wasm.extend(section(5, mem));
        wasm.extend(section(7, &exports));
        wasm.extend(section(10, &[1, 4, 0, 0x42, 0, 0x0b]));
        wasm
    };
    let src = format!("{QUOTE}\n{CALL}");
    // 513 pages de mémoire.
    let e = one(
        &app(&src, vec![("tarifs.wasm".into(), build(None, &[1, 0, 0x81, 0x04]))]),
        "E0550",
    );
    assert!(
        e.message
            .starts_with("no call can run extension module `ext/tarifs.wasm`: its memory starts at 33619968 bytes"),
        "{}",
        e.message
    );
    assert!(
        e.fix.contains("32 MiB of memory and 4 tables of 65536 elements"),
        "{}",
        e.fix
    );
    // Une table de dix millions d'éléments.
    let table = [1, 0x70, 0, 0x80, 0xad, 0xe2, 0x04];
    let e = one(
        &app(&src, vec![("tarifs.wasm".into(), build(Some(&table), &[1, 0, 1]))]),
        "E0550",
    );
    assert!(
        e.message.contains("it declares more than a call may hold"),
        "{}",
        e.message
    );
}
