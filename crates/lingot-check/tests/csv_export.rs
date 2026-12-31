//! Exports CSV : `download "<chemin>" (...) from <vue>(...) as csv` (8
//! décembre 2026). Ce que la compilation admet et refuse, avec un code
//! (E0605, E0306, E0101, E0130) et une correction qui compile ; en-têtes
//! traduits dans une application à `[i18n]` ; la route dans `lingot access`.

use lingot_check::ir::*;
use lingot_check::report::{routes, settings};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"books\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/b.redb\"\n";

const SOURCE: &str = "
table entries (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  label text not null,
  amount decimal(2) not null,
  doc file
);

view my_entries(q text = null) as
  select e.id, e.label, e.amount
  from entries e where e.owner = session.user_id and (:q is null or contains(e.label, :q))
  order by e.id page 50;
policy my_entries: authenticated;

view top_entries() as
  select e.id, e.label as item.label, e.amount from entries e where e.owner = session.user_id
  order by e.amount desc limit 20;
policy top_entries: authenticated;

view one_entry(id id) returns one as select e.id, e.label from entries e where e.id = :id;
policy one_entry: exists (select 1 from entries e where e.id = :id and e.owner = session.user_id);

view entry_doc(id id) returns one as select e.doc from entries e where e.id = :id;
policy entry_doc: exists (select 1 from entries e where e.id = :id and e.owner = session.user_id);

view with_list() as
  select e.id, array(select x.label from entries x where x.id = e.id order by x.id limit 5) as same
  from entries e where e.owner = session.user_id order by e.id page 50;
policy with_list: authenticated;

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into())],
        ..Default::default()
    }
}

#[track_caller]
fn program(set: &SourceSet) -> Program {
    let res = check(set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn refused(extra: &str, code: &str, words: &[&str]) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert_eq!(res.errors.len(), 1, "{extra}: {:#?}", res.errors);
    let e = res.errors[0].clone();
    assert_eq!(e.code, code, "{extra}: {e:?}");
    assert!(e.line > 0 && !e.fix.is_empty(), "{e:?}");
    for w in words {
        assert!(
            e.message.contains(w) || e.fix.contains(w),
            "{extra}: `{w}` missing from {e:?}"
        );
    }
    e
}

#[test]
fn a_list_view_is_exported_with_its_column_names() {
    let p = program(&app(
        "download \"/exports/entries.csv\" (q text = null) from my_entries(q => :q) as csv;
download \"/exports/top.csv\" () from top_entries() as csv;",
    ));
    assert_eq!(p.downloads.len(), 2);
    let d = &p.downloads[0];
    let csv = d.csv.as_ref().unwrap();
    assert!(!d.image && !d.shared);
    assert_eq!(csv.file_name, "entries.csv");
    assert_eq!(
        csv.headers,
        vec![
            CsvHeader::Name("id".into()),
            CsvHeader::Name("label".into()),
            CsvHeader::Name("amount".into())
        ]
    );
    assert_eq!(csv.types, vec![ColType::Id, ColType::Text, ColType::Decimal(2)]);
    // Alias pointé : le chemin entier ; vue à `limit` admise.
    let top = p.downloads[1].csv.as_ref().unwrap();
    assert_eq!(top.headers[1], CsvHeader::Name("item.label".into()));
    // Dans `lingot access` : une route `csv`, sous la règle de la vue.
    let r = routes(&p);
    let line = r.iter().find(|r| r.path == "/exports/entries.csv").unwrap();
    assert_eq!(
        (line.method, line.via, line.policy.as_str()),
        ("get", "csv", "authenticated")
    );
    // Le mot `csv` n'est pas réservé.
    program(&app("table csv (id id primary key, csv text not null);
view csv(id id) returns one as select c.csv from csv c where c.id = :id;
policy csv: public;"));
}

#[test]
fn the_view_must_be_a_list_of_values() {
    let e = refused(
        "download \"/exports/one.csv\" (id id) from one_entry(id => :id) as csv;",
        "E0605",
        &["one row", "page"],
    );
    assert!(e.fix.contains("page 500"), "{e:?}");
    refused(
        "download \"/exports/doc.csv\" (id id) from entry_doc(id => :id) as csv;",
        "E0605",
        &["a file"],
    );
    refused(
        "download \"/exports/same.csv\" () from with_list() as csv;",
        "E0605",
        &["same", "one value"],
    );
    // Un fichier sans `as csv` reste un téléchargement ; une vue de liste
    // sans `as csv` reste refusée.
    program(&app("download \"/docs/{id}\" (id id) from entry_doc(id => :id);"));
    refused(
        "download \"/exports/entries.csv\" () from my_entries();",
        "E0605",
        &["does not return a `file`"],
    );
}

#[test]
fn the_last_segment_is_a_safe_file_name() {
    refused(
        "download \"/exports/{q}\" (q text) from my_entries(q => :q) as csv;",
        "E0605",
        &[".csv"],
    );
    for path in [
        "/exports/entries",
        "/exports/Entries.csv",
        "/exports/.csv",
        "/exports/.hidden.csv",
        "/exports/a~b.csv",
        "/",
    ] {
        let e = refused(
            &format!("download \"{path}\" (q text = null) from my_entries(q => :q) as csv;"),
            "E0605",
            &[".csv"],
        );
        assert!(e.fix.contains("/exports/posts.csv"), "{e:?}");
    }
    let long = format!("/x/{}.csv", "a".repeat(97));
    refused(
        &format!("download \"{long}\" () from my_entries() as csv;"),
        "E0605",
        &["file name"],
    );
    // Un paramètre avant le nom ; 100 caractères au plus.
    program(&app(&format!(
        "download \"/e/{{q}}/{}.csv\" (q text) from my_entries(q => :q) as csv;",
        "a".repeat(96)
    )));
}

#[test]
fn an_export_reads_every_page_itself() {
    refused(
        "download \"/exports/entries.csv\" (cursor text = null) from my_entries(cursor => :cursor) as csv;",
        "E0605",
        &["cursor", "every page"],
    );
    let e = refused(
        "download \"/exports/entries.csv\" (limit int = null) from my_entries(limit => :limit) as csv;",
        "E0212",
        &["limit"],
    );
    assert!(e.message.contains("page size is fixed"), "{e:?}");
}

#[test]
fn an_operator_view_is_not_exported() {
    let set = SourceSet {
        toml: Some(format!("{TOML}[operator]\ntoken_env = \"OP\"\nheader = \"X-Op\"\n")),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{SOURCE}
view all_entries() as select e.id, e.label from entries e order by e.id page 50;
policy all_entries: operator;
download \"/exports/all.csv\" () from all_entries() as csv;"
            ),
        )],
        templates: vec![("login.html".into(), LOGIN.into())],
        ..Default::default()
    };
    let res = check(&set);
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert_eq!(res.errors[0].code, "E0306");
}

#[test]
fn only_as_image_or_as_csv_follow_the_view() {
    for decl in [
        "download \"/exports/entries.csv\" () from my_entries() as xlsx;",
        "download \"/exports/entries.csv\" () from my_entries() csv;",
        "download \"/exports/entries.csv\" () from my_entries() as csv as image;",
    ] {
        let res = check(&app(decl));
        let e = res.errors.first().unwrap_or_else(|| panic!("{decl}"));
        assert_eq!(e.code, "E0101", "{decl}: {:#?}", res.errors);
        assert!(!e.fix.is_empty(), "{e:?}");
    }
    let e = &check(&app("download \"/x.csv\" () from my_entries() as xlsx;")).errors[0];
    assert!(e.fix.contains("as csv") && e.fix.contains("as image"), "{e:?}");
}

#[test]
fn max_export_rows_is_a_bounded_setting() {
    let p = program(&app("download \"/exports/entries.csv\" () from my_entries() as csv;"));
    assert_eq!(p.config.max_export_rows, DEFAULT_MAX_EXPORT_ROWS);
    assert!(!settings(&p).iter().any(|s| s.name == "[server] max_export_rows"));
    let mut set = app("");
    set.toml = Some(TOML.replace("port = 8080\n", "port = 8080\nmax_export_rows = 5000\n"));
    let p = program(&set);
    assert_eq!(p.config.max_export_rows, 5000);
    let s = settings(&p);
    let s = s.iter().find(|s| s.name == "[server] max_export_rows").unwrap();
    assert_eq!((s.value.as_str(), s.default.as_str()), ("5000", "1000000"));
    for bad in ["999", "10000001", "-1", "lots"] {
        let mut set = app("");
        set.toml = Some(TOML.replace("port = 8080\n", &format!("port = 8080\nmax_export_rows = {bad}\n")));
        let res = check(&set);
        assert_eq!(res.errors[0].code, "E0130", "{bad}: {:#?}", res.errors);
        assert!(res.errors[0].fix.contains("max_export_rows = 1000000"));
    }
}

/// #46 : les places d'export se déclarent, bornées, et se voient au rapport.
#[test]
fn exports_in_progress_are_bounded_settings() {
    let p = program(&app(""));
    assert_eq!((p.config.max_exports, p.config.max_exports_per_client), (8, 2));
    assert!(!settings(&p).iter().any(|s| s.name.contains("max_exports")));
    let mut set = app("");
    set.toml = Some(TOML.replace(
        "port = 8080\n",
        "port = 8080\nmax_exports = 20\nmax_exports_per_client = 5\n",
    ));
    let p = program(&set);
    assert_eq!((p.config.max_exports, p.config.max_exports_per_client), (20, 5));
    let s = settings(&p);
    for (name, value, default) in [
        ("[server] max_exports", "20", "8"),
        ("[server] max_exports_per_client", "5", "2"),
    ] {
        let s = s.iter().find(|s| s.name == name).unwrap();
        assert_eq!((s.value.as_str(), s.default.as_str()), (value, default));
    }
    for (key, default) in [("max_exports", 8), ("max_exports_per_client", 2)] {
        for bad in ["0", "65", "-1", "lots"] {
            let mut set = app("");
            set.toml = Some(TOML.replace("port = 8080\n", &format!("port = 8080\n{key} = {bad}\n")));
            let res = check(&set);
            assert_eq!(res.errors[0].code, "E0130", "{key} {bad}: {:#?}", res.errors);
            assert!(res.errors[0].fix.contains(&format!("{key} = {default}")));
        }
    }
}

// --- Application traduite : en-têtes tirés des catalogues. ---

const TOML_I18N: &str = "name = \"books\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/b.redb\"\n[i18n]\nlanguages = \"fr en\"\n";

const LOGIN_I18N: &str = "<!doctype html><html lang=\"{{request.lang}}\"><body><form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form></body></html>";

fn translated(fr: &str, en: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML_I18N.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{SOURCE}\ndownload \"/exports/entries.csv\" () from my_entries() as csv;"),
        )],
        templates: vec![("login.html".into(), LOGIN_I18N.into())],
        messages: vec![
            ("en.toml".into(), format!("login.go = \"Sign in\"\n{en}")),
            ("fr.toml".into(), format!("login.go = \"Se connecter\"\n{fr}")),
        ],
        ..Default::default()
    }
}

const FR: &str =
    "csv.my_entries.id = \"Numéro\"\ncsv.my_entries.label = \"Libellé\"\ncsv.my_entries.amount = \"Montant\"\n";
const EN: &str =
    "csv.my_entries.id = \"Number\"\ncsv.my_entries.label = \"Label\"\ncsv.my_entries.amount = \"Amount\"\n";

#[test]
fn headers_come_from_the_catalogs_of_a_translated_application() {
    let p = program(&translated(FR, EN));
    let csv = p.downloads[0].csv.as_ref().unwrap();
    let i18n = p.i18n.as_ref().unwrap();
    let keys: Vec<&str> = csv
        .headers
        .iter()
        .map(|h| match h {
            CsvHeader::Message(k) => i18n.keys[*k].name.as_str(),
            CsvHeader::Name(n) => panic!("{n}"),
        })
        .collect();
    assert_eq!(
        keys,
        ["csv.my_entries.id", "csv.my_entries.label", "csv.my_entries.amount"]
    );
}

#[test]
fn header_messages_are_complete_plain_and_used() {
    // Clés manquantes : une erreur sur la déclaration, avec les lignes à
    // écrire ; la correction compile.
    let res = check(&translated(
        "csv.my_entries.id = \"Numéro\"\n",
        "csv.my_entries.id = \"Number\"\n",
    ));
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    let e = &res.errors[0];
    assert_eq!((e.code, e.file.as_str()), ("E0605", "app.lingot"));
    assert!(
        e.message.contains("`csv.my_entries.label`") && e.message.contains("`csv.my_entries.amount`"),
        "{e:?}"
    );
    assert!(
        e.fix.contains("messages/fr.toml") && e.fix.contains("`csv.my_entries.label = \"...\"`"),
        "{e:?}"
    );
    // Une clé de trop sous le préfixe de la vue.
    let res = check(&translated(
        &format!("{FR}csv.my_entries.total = \"Total\"\n"),
        &format!("{EN}csv.my_entries.total = \"Total\"\n"),
    ));
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].message.contains("`csv.my_entries.total` names no column"));
    assert!(res.errors[0].fix.contains("`amount`"));
    // Un en-tête à paramètre, ou au pluriel.
    let res = check(&translated(
        &FR.replace("\"Montant\"", "\"Montant {cur}\""),
        &EN.replace("\"Amount\"", "\"Amount {cur}\""),
    ));
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].message.contains("takes parameters"), "{:#?}", res.errors);
    // Les clés des en-têtes ne sont pas « inutilisées » : aucun gabarit ne
    // les appelle, la déclaration `as csv` suffit.
    program(&translated(FR, EN));
    // Sans export de la vue, la même clé est inutilisée (E0228).
    let mut set = translated(FR, EN);
    set.files[0].1 = SOURCE.to_string();
    let res = check(&set);
    assert!(
        res.errors
            .iter()
            .any(|e| e.code == "E0228" && e.message.contains("csv.my_entries.id")),
        "{:#?}",
        res.errors
    );
}

/// Rapport n° 80, m1 : une faute autour de `local` nomme `as csv local`.
#[test]
fn a_misplaced_local_names_the_forms_of_an_export() {
    for (src, word) in [
        (
            "download \"/e.csv\" () from top_entries() as csv lcoal;",
            "as csv local",
        ),
        (
            "download \"/e.csv\" () from top_entries() as local csv;",
            "as csv local",
        ),
        (
            "download \"/e.csv\" () from top_entries() as image local;",
            "only follows `as csv`",
        ),
    ] {
        let res = check(&app(src));
        assert_eq!(res.errors.len(), 1, "{src}: {:#?}", res.errors);
        let e = &res.errors[0];
        assert!(e.fix.contains(word), "{src}: {e:?}");
    }
}

/// Rapport n° 80, m2 : `as csv local` sans `[i18n]` n'a pas d'effet ; une
/// note le dit.
#[test]
fn a_local_export_without_languages_is_noted() {
    let p = program(&app("download \"/e.csv\" () from top_entries() as csv local;"));
    assert!(
        p.role_notes
            .iter()
            .any(|n| n.contains("\"/e.csv\"") && n.contains("no `[i18n]`")),
        "{:?}",
        p.role_notes
    );
    let text = lingot_check::report::access_text(&p);
    assert!(text.contains("csv local get /e.csv"), "{text}");
    let p = program(&app("download \"/e.csv\" () from top_entries() as csv;"));
    assert!(
        !p.role_notes.iter().any(|n| n.contains("\"/e.csv\"")),
        "{:?}",
        p.role_notes
    );
}

/// Rapport n° 81, m4 : `type` hors de `through f` dit où il s'écrit.
#[test]
fn a_misplaced_type_says_it_follows_through() {
    for src in [
        "download \"/e.csv\" () from top_entries() as csv type \"text/csv\";",
        "download \"/e.csv\" () from top_entries() type \"text/csv\";",
    ] {
        let res = check(&app(src));
        assert_eq!(res.errors.len(), 1, "{src}: {:#?}", res.errors);
        assert!(
            res.errors[0].fix.contains("only follows `through f`"),
            "{src}: {:?}",
            res.errors[0]
        );
    }
}
