//! Appel d'une fonction d'extension par ligne, dans la projection d'une vue
//! (13 décembre 2026) : ce que la vérification admet, ce qu'elle refuse et
//! ce qu'elle annonce. Le module est celui de l'exemple,
//! `examples/extension/app/ext/tarifs.wasm`.

use lingot_check::ir::CExpr;
use lingot_check::{SourceSet, check, report};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"ext\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ext.redb\"\n";

const BASE: &str = "
table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  base_cents int not null,
  season text not null,
  doc file
);
extern function quote(base_cents int, nights int, guests int, season text) returns int from \"tarifs.wasm\";
extern function week_label(base_cents int, season text) returns text from \"tarifs.wasm\";
extern function read_listings(doc file) returns json from \"tarifs.wasm\";
extern function listings_csv(doc json) returns file from \"tarifs.wasm\";
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app_with(toml: &str, extra: &str) -> SourceSet {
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

fn app(extra: &str) -> SourceSet {
    app_with(TOML, extra)
}

/// Une vue `v` de `listings` : `select <items> from listings l where
/// l.owner = session.user_id <tail>`.
fn view(items: &str, tail: &str) -> String {
    format!(
        "view v(nights int) as select {items} from listings l where l.owner = session.user_id {tail};\npolicy v: authenticated;"
    )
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

#[test]
fn a_view_calls_a_function_as_a_whole_selected_column() {
    let src = app(&view(
        "l.id, quote(l.base_cents, :nights, 2, l.season) as total, week_label(l.base_cents * 2, lower(l.season)) as week",
        "order by l.id page 20 max 50",
    ));
    let res = check(&src);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let v = &p.views[p.view("v").unwrap()];
    assert!(matches!(&v.query.project[1], CExpr::Ext(f, args) if f.name == "quote" && args.len() == 4));
    let calls: Vec<(&str, &str)> = v.row_calls().iter().map(|(c, f)| (*c, f.name.as_str())).collect();
    assert_eq!(calls, [("total", "quote"), ("week", "week_label")]);
    // La borne : la plus grande page, fois les colonnes calculées.
    assert_eq!((v.rows_max(), v.calls_max()), (50, 100));
    // `returns one` : un appel par colonne ; `limit n` : n.
    for (decl, max) in [
        (
            "view o(id id) returns one as select l.id, week_label(l.base_cents, l.season) as week from listings l where l.id = :id and l.owner = session.user_id;\npolicy o: authenticated;",
            1,
        ),
        (
            "view o() as select l.id, week_label(l.base_cents, l.season) as week from listings l where l.owner = session.user_id order by l.id limit 7;\npolicy o: authenticated;",
            7,
        ),
        // Une vue groupée : l'appel porte sur le groupe.
        (
            "view o() as select l.season, quote(sum(l.base_cents), 1, 1, l.season) as total from listings l where l.owner = session.user_id group by l.season order by l.season limit 3;\npolicy o: authenticated;",
            3,
        ),
    ] {
        let res = check(&app(decl));
        assert!(res.errors.is_empty(), "{decl}: {:#?}", res.errors);
        let p = res.program.unwrap();
        assert_eq!(p.views[p.view("o").unwrap()].calls_max(), max, "{decl}");
    }
}

/// Hors de la projection, l'appel coûterait autant que la table et aucun
/// index ne le servirait : refusé, avec la voie de sortie.
#[test]
fn e0553_no_call_in_where_order_by_group_by_or_a_subquery() {
    let call = "week_label(l.base_cents, l.season)";
    for (what, decl) in [
        (
            "where",
            format!(
                "view v() as select l.id from listings l where l.owner = session.user_id and {call} = 'x' limit 10;\npolicy v: authenticated;"
            ),
        ),
        ("order by", view("l.id", &format!("order by {call} limit 10"))),
        (
            "order by an alias",
            view(&format!("l.id, {call} as week"), "order by week limit 10"),
        ),
        (
            "group by",
            view("count(*) as n", &format!("group by {call} order by n limit 10")),
        ),
        (
            "inside another expression",
            view(&format!("l.id, upper({call}) as week"), "order by l.id limit 10"),
        ),
        (
            "array",
            view(
                &format!("l.id, array(select {call} as w from listings m where m.owner = l.owner limit 3) as ws"),
                "order by l.id limit 10",
            ),
        ),
        (
            "policy",
            "view v() as select l.id from listings l where l.owner = session.user_id limit 10;\npolicy v: week_label(1, 'mid') = 'x';".to_string(),
        ),
        (
            "sort (...)",
            format!(
                "view v() as select l.id, {call} as week from listings l where l.owner = session.user_id order by l.id limit 10 sort (week);\npolicy v: authenticated;"
            ),
        ),
    ] {
        let errs = errors(&app(&decl));
        assert!(
            !errs.is_empty() && errs.iter().any(|e| e.code == "E0553"),
            "{what}: {errs:#?}"
        );
        let e = errs.iter().find(|e| e.code == "E0553").unwrap();
        assert!(
            // 26 décembre 2026 : troisième place, le `check` d'une vue.
            e.message.contains("as a whole selected column of a view, or in the condition of a view's `check`"),
            "{what}: {}",
            e.message
        );
        // La correction dit d'écrire la valeur dans une colonne et de filtrer dessus.
        assert!(
            e.fix.contains("select week_label(x.col) as v")
                && e.fix.contains("store it")
                && e.fix.contains("filter on `col`"),
            "{what}: {}",
            e.fix
        );
    }
}

#[test]
fn e0553_arguments_and_result_are_plain_values_of_the_declared_types() {
    // Un `file` ne passe pas par ligne, ni en argument ni en résultat.
    let e = one(
        &app(&view("l.id, read_listings(l.doc) as rows", "order by l.id limit 10")),
        "E0553",
    );
    assert_eq!(
        e.message,
        "extension function `read_listings` takes or returns a `file`: it is not called once per row of a view"
    );
    assert!(e.fix.contains("download"), "{}", e.fix);
    // Nombre et types des arguments.
    let e = one(
        &app(&view(
            "l.id, week_label(l.base_cents) as week",
            "order by l.id limit 10",
        )),
        "E0553",
    );
    assert_eq!(e.message, "extension function `week_label` takes 2 arguments, found 1");
    assert!(
        e.fix
            .contains("select week_label(<base_cents int>, <season text>) as <name>"),
        "{}",
        e.fix
    );
    let e = one(
        &app(&view(
            "l.id, week_label(l.title, l.season) as week",
            "order by l.id limit 10",
        )),
        "E0553",
    );
    assert_eq!(
        e.message,
        "argument `base_cents` of `week_label` is a `int`, found a `text`"
    );
    // Un argument ne lit pas une autre table.
    let e = one(
        &app(&view(
            "l.id, week_label((select count(*) from listings m where m.owner = l.owner), l.season) as week",
            "order by l.id limit 10",
        )),
        "E0553",
    );
    assert_eq!(e.message, "argument `base_cents` of `week_label` is a subquery");
    // Sans nom, comme toute expression projetée.
    one(
        &app(&view(
            "l.id, week_label(l.base_cents, l.season)",
            "order by l.id limit 10",
        )),
        "E0206",
    );
}

/// Une action ne gagne rien : l'appel y reste la valeur entière d'un `let`.
#[test]
fn e0553_the_query_of_an_action_does_not_call_per_row() {
    for body in [
        "let w = select week_label(l.base_cents, l.season) from listings l where l.id = :id and l.owner = session.user_id;",
        "insert into listings (title, base_cents, season) select week_label(l.base_cents, l.season), 1, 'mid' from listings l where l.id = :id and l.owner = session.user_id;",
    ] {
        let src = format!("action a(id id) as begin {body} end;\npolicy a: authenticated;");
        one(&app(&src), "E0553");
    }
}

/// Une vue qui appelle un module par ligne ne passe pas ensuite par un
/// autre appel ; elle s'exporte telle quelle en CSV.
#[test]
fn e0605_a_view_that_calls_per_row_is_not_read_through_another_function() {
    let v = "view offers() as select l.id, week_label(l.base_cents, l.season) as week from listings l where l.owner = session.user_id order by l.id page 100;\npolicy offers: authenticated;";
    let e = one(
        &app(&format!(
            "{v}\ndownload \"/exports/offers\" () from offers() through listings_csv;"
        )),
        "E0605",
    );
    assert!(
        e.message
            .contains("but the view already calls `week_label` for each row (column `week`)"),
        "{}",
        e.message
    );
    assert!(e.fix.contains("as csv"), "{}", e.fix);
    let ok = check(&app(&format!(
        "{v}\ndownload \"/exports/offers.csv\" () from offers() as csv;"
    )));
    assert!(ok.errors.is_empty(), "{:#?}", ok.errors);
}

#[test]
fn check_access_and_explain_show_the_calls_and_their_bound() {
    let v = "view offers() as select l.id, week_label(l.base_cents, l.season) as week, quote(l.base_cents, 2, 2, l.season) as two from listings l where l.owner = session.user_id order by l.id page 20;\npolicy offers: authenticated;\ndownload \"/exports/offers.csv\" () from offers() as csv;";
    let p = check(&app(v)).program.unwrap();
    // `lingot check` : le nombre d'appels d'une lecture au plus.
    let lines = report::view_call_lines(&p);
    assert_eq!(
        lines.iter().map(|l| l.as_str()).collect::<Vec<_>>(),
        [
            &format!(
                "view `offers` calls `week_label`, `quote` once per rendered row: at most 40 calls per read, under `[extensions] view_fuel` (20000000 units, 500000 per call when every row is rendered; a call costs {} units before its first instruction)",
                p.externs[0].module.instance_fuel()
            ),
            &format!(
                "get /exports/offers.csv exports view `offers` as CSV: 2 calls per exported row, all under `[extensions] fuel` (100000000 units for the whole export: fewer than {} rows, past which it stops with `too_costly`; raise `fuel`, at most 10000000000)",
                100_000_000 / (2 * p.externs[0].module.instance_fuel())
            ),
            // Rapport n° 68 (M2) : la part des fils et le compte par adresse.
            &"reads that call a module hold at most 50 % of the server threads at once (`[extensions] view_share_percent`); one that waits more than 1 s for its place gets `429 extension_busy`. The accounts of one client address share 120 budgets of `fuel` per minute for these reads (`[extensions] address_budgets_per_minute`), each account 30 (`budgets_per_minute`)".to_string(),
        ]
    );
    // Une page pleine qui ne tient pas dans la borne : dit à la vérification.
    let wide = "view wide() as select l.id, week_label(l.base_cents, l.season) as week, quote(l.base_cents, 2, 2, l.season) as two from listings l where l.owner = session.user_id order by l.id page 20 max 1000;\npolicy wide: authenticated;";
    let low = format!("{TOML}[extensions]\nview_fuel = 1000000\n");
    let q = check(&app_with(&low, wide)).program.unwrap();
    let notes = report::view_call_lines(&q);
    // Rapport n° 68 (M2) : la troisième ligne dit la part des fils.
    assert_eq!(notes.len(), 3, "{notes:#?}");
    assert!(
        notes[1].starts_with("view `wide` cannot render a full read: its 2000 calls cost ")
            && notes[1].contains("over `[extensions] view_fuel` (1000000 units)")
            && notes[1].contains("raise `view_fuel`"),
        "{}",
        notes[1]
    );
    // `lingot access`, texte et JSON.
    let text = report::access_text(&p);
    assert!(text.contains(&format!("  {}\n", lines[0])), "{text}");
    assert!(text.contains("called by: view offers (per row)"), "{text}");
    assert!(
        text.contains("  extension: week_label from ext/tarifs.wasm as `week`, once per rendered row (at most 20 per read) (code outside the verified source, sandboxed)"),
        "{text}"
    );
    let json = report::access_json(&p);
    assert!(
        json.contains("\"extensions\":[\"week_label from ext/tarifs.wasm as `week`, once per rendered row (at most 20 per read)\",\"quote from ext/tarifs.wasm as `two`, once per rendered row (at most 20 per read)\"]"),
        "{json}"
    );
    assert!(json.contains("\"callers\":[\"view offers (per row)\"]"), "{json}");
    // `lingot explain` : l'appel dans le plan, et la borne.
    let e = report::explain(&p, "offers").unwrap();
    let plan = report::explain_text(&e);
    assert!(
        plan.contains("Call week_label(listings.base_cents, listings.season) as week (ext/tarifs.wasm): once per rendered row, after `limit` and the page; at most 20 per read, all under view_fuel 20000000"),
        "{plan}"
    );
    assert!(plan.contains("extension calls at most: 40 per read\n"), "{plan}");
    assert!(report::explain_json(&e).contains("\"extension_calls_bound\":40"));
    // Une vue sans appel ne voit rien changer.
    let plain = check(&app(
        "view plain() as select l.id from listings l where l.owner = session.user_id limit 5;\npolicy plain: authenticated;",
    ))
    .program
    .unwrap();
    assert!(report::view_call_lines(&plain).is_empty());
    let e = report::explain(&plain, "plain").unwrap();
    assert!(!report::explain_json(&e).contains("extension_calls_bound"));
    assert!(!report::explain_text(&e).contains("extension calls"));
}

/// `[extensions] view_fuel` : une clé, un défaut, un plancher, un plafond
/// dur ; `lingot access` liste une valeur qui s'écarte du défaut.
#[test]
fn view_fuel_is_declared_within_its_hard_cap() {
    let v = "view offers() as select l.id, week_label(l.base_cents, l.season) as week from listings l where l.owner = session.user_id order by l.id page 20;\npolicy offers: authenticated;";
    let raised = format!("{TOML}[extensions]\nview_fuel = 500000000\n");
    let p = check(&app_with(&raised, v)).program.unwrap();
    assert_eq!(p.config.ext.view_fuel, 500_000_000);
    assert_eq!(p.externs[0].view_fuel, 500_000_000);
    assert!(
        report::access_text(&p).contains("[extensions] view_fuel = 500000000 (default 20000000)"),
        "{}",
        report::access_text(&p)
    );
    for bad in ["99999", "1000000001", "many"] {
        let toml = format!("{TOML}[extensions]\nview_fuel = {bad}\n");
        let errs = errors(&app_with(&toml, v));
        assert_eq!(errs.len(), 1, "{bad}: {errs:#?}");
        assert_eq!(errs[0].code, "E0130");
        assert_eq!(
            errs[0].message,
            "`view_fuel` must be a number between 100000 and 1000000000"
        );
        assert!(
            errs[0].fix.contains("view_fuel = 20000000") && errs[0].fix.contains("up to 1000000000"),
            "{}",
            errs[0].fix
        );
    }
}
