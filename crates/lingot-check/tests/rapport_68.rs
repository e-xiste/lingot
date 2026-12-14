//! Rapport n° 68 (14 décembre 2026).
//!
//! M1 : une **référence** libre (une clé étrangère qu'un `update` écrit sous
//! `unscoped`, sans rôle global prouvé) ne relie plus rien. Avant, un compte
//! rangeait le dossier d'un autre sous son client (`attach`, `unscoped
//! (cases)`), puis s'en faisait le référent par `my_client(client_ref)` :
//! `lingot check` rendait `ok`, et l'ancien référent recevait 403.
//!
//! Les sources sont celles du testeur (`essais/testeur-68/g1`, `g3`) et les
//! variantes qu'il a relevées sans les exécuter.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r68\"\n[data]\npath = \"data/r.redb\"\n";

const BASE: &str = "
table clients (id id primary key, user_id id not null default session.user_id references auth_user(id) on delete cascade, name text not null);
table cases (id id primary key, client_ref id references clients(id) on delete set null, staff_id id references auth_user(id) on delete set null, title text not null, k2 text, k2_until timestamp, unique (k2));
action new_client(name text) as begin insert into clients (name) values (:name); end;
policy new_client: authenticated;
predicate my_client(client id) as exists (select 1 from clients c where c.id = :client and c.user_id = session.user_id);
predicate manages(case_id id) as exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action rename_case(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy rename_case: manages(:case_id);
";

/// `attach` du testeur : la référence posée sous `unscoped (cases)`.
const ATTACH: &str = "
action attach(case_id id, client id) as begin check my_client(:client) else 'no'; update cases set client_ref = :client where id = :case_id; end;
policy attach: authenticated unscoped (cases);
";

/// Les erreurs : (code, message, correction).
fn errors(source: &str) -> Vec<(String, String, String)> {
    check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{BASE}{source}"))],
        ..Default::default()
    })
    .errors
    .iter()
    .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
    .collect()
}

/// L'action `action` est refusée par E0305, qui nomme la colonne libre,
/// l'action qui la rend libre et sa dérogation.
fn refused(source: &str, action: &str, col: &str, by: &str, table: &str) {
    let errs = errors(source);
    let hit = errs
        .iter()
        .find(|e| e.0 == "E0305" && e.1.starts_with(&format!("action `{action}` ")))
        .unwrap_or_else(|| panic!("no E0305 on `{action}`: {errs:#?}"));
    assert!(hit.1.contains(&format!("`{col}`")), "{}", hit.1);
    assert!(hit.1.contains(&format!("action `{by}`")), "{}", hit.1);
    assert!(hit.1.contains(&format!("`unscoped ({table})`")), "{}", hit.1);
    assert!(
        hit.2
            .contains(&format!("make the policy of `{by}` control the row of `{table}`")),
        "{}",
        hit.2
    );
}

fn admitted(source: &str) {
    let errs = errors(source);
    assert!(errs.is_empty(), "{errs:#?}");
}

#[test]
fn the_attack_of_the_report_is_refused() {
    // `essais/testeur-68/g1`.
    let src = format!(
        "{ATTACH}
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;"
    );
    refused(&src, "promote", "cases.client_ref", "attach", "cases");
    assert_eq!(errors(&src).len(), 1);
}

#[test]
fn the_attack_without_the_check_is_refused() {
    let src = "
action attach(case_id id, client id) as begin update cases set client_ref = :client where id = :case_id; end;
policy attach: authenticated unscoped (cases);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;";
    refused(src, "promote", "cases.client_ref", "attach", "cases");
}

#[test]
fn a_value_the_policy_controls_does_not_make_the_row_controlled() {
    // La valeur `:client` est à l'appelant, la ligne de `cases` non.
    let src = "
action attach(case_id id, client id) as begin update cases set client_ref = :client where id = :case_id; end;
policy attach: my_client(:client) unscoped (cases);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;";
    refused(src, "promote", "cases.client_ref", "attach", "cases");
}

#[test]
fn a_token_issued_through_a_free_reference_is_not_proven() {
    // `essais/testeur-68/g3`.
    let src = format!(
        "{ATTACH}
action emit(case_id id) as begin let t = random_token(); update cases set k2 = :t, k2_until = now() + interval '1 day' where id = :case_id and my_client(client_ref); return :t as t; end;
policy emit: authenticated;
action consume(token text) as begin update cases set staff_id = session.user_id, k2 = null where k2 = :token and k2_until > now(); end;
policy consume: authenticated;"
    );
    refused(&src, "emit", "cases.client_ref", "attach", "cases");
    let errs = errors(&src);
    assert!(
        errs.iter()
            .any(|e| e.1.starts_with("action `consume` ") && e.1.contains("issues the token")),
        "{errs:#?}"
    );
}

#[test]
fn a_title_written_through_a_free_reference_is_refused_too() {
    // Variante g2 : fermée. Rien ne « s'inscrit » dans une référence : on y
    // déplace la ligne d'un autre.
    let src = format!(
        "{ATTACH}
action retitle(case_id id, title text) as begin update cases set title = :title where id = :case_id and my_client(client_ref); end;
policy retitle: authenticated;
action drop_case(case_id id) as begin delete from cases where id = :case_id and my_client(client_ref); end;
policy drop_case: authenticated;"
    );
    refused(&src, "retitle", "cases.client_ref", "attach", "cases");
    refused(&src, "drop_case", "cases.client_ref", "attach", "cases");
}

#[test]
fn a_policy_that_joins_through_a_free_reference_controls_nothing() {
    // Variante g5.
    let src = format!(
        "{ATTACH}
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id; end;
policy promote: exists (select 1 from cases k join clients c on c.id = k.client_ref where k.id = :case_id and c.user_id = session.user_id);"
    );
    refused(&src, "promote", "cases.client_ref", "attach", "cases");
}

#[test]
fn a_free_reference_compared_to_a_controlled_parameter_covers_nothing() {
    // Forme (C) : `client_ref = :client`, `:client` à l'appelant.
    let src = format!(
        "{ATTACH}
action promote(client id) as begin update cases set staff_id = session.user_id where client_ref = :client; end;
policy promote: my_client(:client);"
    );
    refused(&src, "promote", "cases.client_ref", "attach", "cases");
}

#[test]
fn a_free_reference_is_not_laundered_through_a_table_of_members() {
    // La ligne lue par `k.client_ref = :client` n'est pas atteinte : sa clé
    // n'est pas une valeur sûre, `members.case_id` n'est pas de confiance.
    let src = format!(
        "
table members (id id primary key, case_id id not null references cases(id) on delete cascade, user_id id not null default session.user_id references auth_user(id) on delete cascade, unique (case_id, user_id));
{ATTACH}
action enlist(client id) as begin insert into members (case_id) select k.id from cases k where k.client_ref = :client; end;
policy enlist: my_client(:client);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id; end;
policy promote: exists (select 1 from members m where m.case_id = :case_id and m.user_id = session.user_id);"
    );
    let errs = errors(&src);
    assert!(
        errs.iter()
            .any(|e| e.0 == "E0305" && e.1.starts_with("action `promote` ") && e.1.contains("`members.case_id`")),
        "{errs:#?}"
    );
}

#[test]
fn a_free_reference_in_the_middle_of_a_chain_breaks_it() {
    let src = "
table folders (id id primary key, client_ref id references clients(id) on delete set null, name text not null);
table docs (id id primary key, folder_ref id not null references folders(id) on delete cascade, owner id references auth_user(id) on delete set null, title text not null);
action move_folder(folder id, client id) as begin update folders set client_ref = :client where id = :folder; end;
policy move_folder: authenticated unscoped (folders);
action take(doc id) as begin update docs set owner = session.user_id where id = :doc and exists (select 1 from folders f join clients c on c.id = f.client_ref where f.id = docs.folder_ref and c.user_id = session.user_id); end;
policy take: authenticated;";
    refused(src, "take", "folders.client_ref", "move_folder", "folders");
}

#[test]
fn a_reference_set_on_conflict_under_an_exemption_is_free() {
    let src = "
table slots (id id primary key, code text not null, client_ref id references clients(id) on delete set null, holder id references auth_user(id) on delete set null, unique (code));
action grab(code text, client id) as begin insert into slots (code, client_ref) values (:code, :client) on conflict (code) do update set client_ref = excluded.client_ref; end;
policy grab: my_client(:client) unscoped (slots);
action hold(slot id) as begin update slots set holder = session.user_id where id = :slot and my_client(client_ref); end;
policy hold: authenticated;";
    refused(src, "hold", "slots.client_ref", "grab", "slots");
}

#[test]
fn a_free_account_column_compared_to_a_parameter_covers_no_proof() {
    // La forme (C) du rapport n° 67 : `client_id = :me`, `:me =
    // session.user_id`. Elle passait encore.
    let src = "
table cc (id id primary key, staff_id id references auth_user(id) on delete set null, client_id id references auth_user(id) on delete set null, title text not null);
action claim(c id) as begin update cc set client_id = session.user_id where id = :c; end;
policy claim: authenticated unscoped (cc);
action promote2(me id) as begin update cc set staff_id = session.user_id where client_id = :me; end;
policy promote2: :me = session.user_id;
action retitle2(me id, title text) as begin update cc set title = :title where client_id = :me; end;
policy retitle2: :me = session.user_id;";
    let errs = errors(src);
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert!(errs[0].1.starts_with("action `promote2` "), "{}", errs[0].1);
    assert!(
        errs[0].1.contains("action `claim`") && errs[0].1.contains("`unscoped (cc)`"),
        "{}",
        errs[0].1
    );
}

// --- Ce qui reste admis ----------------------------------------------------

#[test]
fn a_reference_written_only_by_an_insert_still_ties_the_row() {
    admitted(
        "
action open_case(client id, title text) as begin insert into cases (client_ref, title) values (:client, :title); end;
policy open_case: my_client(:client);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;",
    );
}

#[test]
fn a_reference_moved_by_whoever_controls_the_row_still_ties_it() {
    // La correction que l'erreur propose : la règle d'`attach` contrôle la
    // ligne, sans `unscoped`.
    admitted(
        "
action attach(case_id id, client id) as begin update cases set client_ref = :client where id = :case_id; end;
policy attach: manages(:case_id) and my_client(:client);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;
action retitle(case_id id, title text) as begin update cases set title = :title where id = :case_id and my_client(client_ref); end;
policy retitle: authenticated;",
    );
}

#[test]
fn emptying_a_reference_under_an_exemption_does_not_free_it() {
    admitted(
        "
action open_case(client id, title text) as begin insert into cases (client_ref, title) values (:client, :title); end;
policy open_case: my_client(:client);
action detach(case_id id) as begin update cases set client_ref = null where id = :case_id; end;
policy detach: authenticated unscoped (cases);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;",
    );
}

#[test]
fn the_exemption_alone_still_compiles_and_a_view_still_reads_by_it() {
    // Sans action qui s'appuie sur la référence libre : la dérogation reste
    // une déclaration, listée par `lingot access`.
    // La valeur est contrôlée (sinon la règle du conteneur gardé refuse
    // `attach`, rapport n° 37) ; la ligne non.
    admitted(
        "
action attach(case_id id, client id) as begin update cases set client_ref = :client where id = :case_id; end;
policy attach: my_client(:client) unscoped (cases);
view mine() as select k.id, k.title from cases k join clients c on c.id = k.client_ref where c.user_id = session.user_id order by k.id limit 50;
policy mine: authenticated;",
    );
}

// ---- M3, m3, m11 : fonctions d'extension dans une vue ----

const EXT_TOML: &str = "name = \"r68\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/r.redb\"\n[ui]\n";

const EXT_BASE: &str = "
table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  base_cents int not null,
  season text not null
);
table picks (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  listing_id id references listings(id) on delete set null
);
extern function week_label(base_cents int, season text) returns text from \"tarifs.wasm\";
view one(id id) returns one as select l.title from listings l where l.id = :id and l.owner = session.user_id;
policy one: authenticated;
";

/// Les erreurs d'une application qui déclare `week_label` (le module de
/// l'exemple) et rend la page `page`.
fn ext_errors(extra: &str, page: &str) -> Vec<(String, String, String)> {
    let module = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap();
    let source =
        format!("{EXT_BASE}{extra}\npage \"/\" () load c = one(id => 1) render \"p.html\" layout \"base.html\";\n");
    check(&SourceSet {
        toml: Some(EXT_TOML.into()),
        files: vec![("app.lingot".into(), source)],
        templates: vec![
            (
                "base.html".into(),
                "<!doctype html><html lang=\"en\"><head><title>T</title></head><body>{{> content}}</body></html>"
                    .into(),
            ),
            ("p.html".into(), format!("<h1>Picks</h1>{page}")),
        ],
        exts: vec![("tarifs.wasm".into(), module)],
        ..Default::default()
    })
    .errors
    .iter()
    .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
    .collect()
}

#[test]
fn a_reference_field_takes_a_view_whose_label_is_computed_by_a_module() {
    // M3 : la décision du 13 décembre promettait ce chemin ; E0524 le
    // refusait (« the label may be null »), et sa correction (`coalesce`
    // autour de l'appel) donnait E0553.
    let src = "
view find_listings(q text = null) as
  select l.id, week_label(l.base_cents, l.season) as label from listings l
  where l.owner = session.user_id and matches(l.title, :q)
  order by rank desc, l.id desc limit 10;
policy find_listings: authenticated;
action pick(listing_id id) as
begin
  check exists (select 1 from listings l where l.id = :listing_id and l.owner = session.user_id) else 'not_found';
  insert into picks (listing_id) values (:listing_id);
end;
policy pick: authenticated;
";
    let page = "<form lingot-action=\"pick\"><label ui=\"label\">Listing <select ui=\"reference find_listings\" \
name=\"listing_id\" required data-reference-labels=\"No match|1 match|# matches|Search failed\">\
<option value=\"\">Search</option></select></label><button ui=\"button\">Save</button></form>";
    assert_eq!(ext_errors(src, page), vec![]);
}

#[test]
fn the_sort_list_of_e0410_leaves_out_the_alias_of_a_call() {
    // m3 : la correction proposait `r`, l'alias de l'appel, qu'E0410 refuse.
    let src = "
view listed() as
  select l.id, l.title, week_label(l.base_cents, l.season) as r from listings l
  where l.owner = session.user_id order by l.id page 20 sort (nope);
policy listed: authenticated;
";
    let errs = ext_errors(src, "");
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].0, "E0410");
    assert!(errs[0].2.contains("`title`"), "{}", errs[0].2);
    assert!(!errs[0].2.contains("`r`"), "{}", errs[0].2);
}

#[test]
fn a_function_named_like_an_aggregate_gives_one_error() {
    // m11 : E0207 (juste), puis un E0214 « neither grouped nor aggregated »
    // sur son appel, lu comme l'agrégat (faux).
    let src = "
extern function count(n int) returns int from \"tarifs.wasm\";
view counted() as
  select l.id, count(l.base_cents) as c from listings l
  where l.owner = session.user_id order by l.id limit 10;
policy counted: authenticated;
";
    let errs = ext_errors(src, "");
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].0, "E0207");
    assert_eq!(errs[0].1, "`count` is a built-in function");
    assert_eq!(errs[0].2, "choose another name, for example `app_count`");
}

#[test]
fn an_id_passed_to_a_module_gets_a_fix_that_applies() {
    // m4 : « change the argument or the type declared » ; or un `id` ne se
    // convertit pas, et E0552 refuse de le déclarer.
    let src = "
view listed() as
  select l.id, week_label(l.id, l.season) as r from listings l
  where l.owner = session.user_id order by l.id limit 10;
policy listed: authenticated;
";
    let errs = ext_errors(src, "");
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].0, "E0553");
    assert_eq!(
        errs[0].1,
        "argument `base_cents` of `week_label` is a `int`, found a `id`"
    );
    assert!(
        errs[0].2.contains("an `id` never crosses into a module")
            && errs[0].2.contains("pass another column of the row"),
        "{}",
        errs[0].2
    );
    assert!(
        !errs[0].2.contains("change the argument or the type declared"),
        "{}",
        errs[0].2
    );
    // La correction appliquée : une autre colonne de la ligne.
    assert_eq!(
        ext_errors(&src.replace("week_label(l.id,", "week_label(l.base_cents,"), ""),
        vec![]
    );
}
