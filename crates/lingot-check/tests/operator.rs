//! L'opérateur : section `[operator]`, règle `operator`, parcours complets,
//! `put` et `delete`, horloge, `schedule`. Ce que la vérification accepte et
//! refuse.

use lingot_check::ir::{Access, CStmt, Method, Policy};
use lingot_check::report::{access, access_json, access_text, explain, explain_json, explain_text};
use lingot_check::{SourceSet, check};

const PLAIN: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n";
const OP: &str = "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
enum booking_status ('pending', 'confirmed', 'cancelled');
table bookings (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  status booking_status not null default 'pending',
  created_at timestamp not null default now()
);
table outbox (id id primary key, kind text not null, booking_id id, body text not null, sent_at timestamp not null default now());
view my_bookings() as
  select b.id, b.status from bookings b where b.owner = session.user_id order by b.id limit 100;
policy my_bookings: authenticated;
action book() as begin insert into bookings (owner) values (session.user_id); end;
policy book: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () load mine = my_bookings() render \"home.html\";
";

/// L'exemple cible du lot, tel qu'il compile.
const EXAMPLE: &str = "
view outbox_all() as select o.id, o.kind, o.booking_id, o.body, o.sent_at from outbox o order by o.id limit 1000;
policy outbox_all: operator;
expose view outbox_all as get \"/_test/outbox\";
action outbox_clear() as begin let n = delete from outbox; return :n as deleted; end;
policy outbox_clear: operator;
expose action outbox_clear as delete \"/_test/outbox\";
expose action clock_set as put \"/_test/clock\";
expose action clock_read as get \"/_test/clock\";
action run_jobs() as
begin
  insert into outbox (kind, booking_id, body)
    select 'booking_cancelled', b.id, 'expired' from bookings b
    where b.status = 'pending' and b.created_at <= now() - interval '2 hours';
  let expired = update bookings set status = 'cancelled'
    where status = 'pending' and created_at <= now() - interval '2 hours';
  return :expired as expired;
end;
policy run_jobs: operator;
expose action run_jobs as post \"/_test/jobs/run\";
schedule run_jobs every interval '60 seconds';
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
const HOME: &str =
    "{{#each mine.rows as b}}<p>{{b.status}}</p>{{/each}}<form lingot-action=\"book\"><button>ok</button></form>";

fn src(toml: &str, extra: &str, home: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into()), ("home.html".into(), home.into())],
        ..Default::default()
    }
}

fn with_op() -> String {
    format!("{PLAIN}{OP}")
}

/// Les erreurs : (code, message, correction). Chacune a une position et une
/// correction.
fn errors(toml: &str, extra: &str, home: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&src(toml, extra, home));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty(), "{e:?}");
        assert!(e.line > 0 && e.column > 0 && !e.file.is_empty(), "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

fn codes(toml: &str, extra: &str) -> Vec<&'static str> {
    errors(toml, extra, HOME).into_iter().map(|e| e.0).collect()
}

fn program(extra: &str) -> lingot_check::ir::Program {
    let res = check(&src(&with_op(), extra, HOME));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

#[test]
fn the_operator_section_is_complete_and_well_formed() {
    assert!(codes(&with_op(), "").is_empty());
    let p = program("");
    let op = p.config.operator.as_ref().unwrap();
    // L'en-tête se compare sans casse : il est gardé en minuscules.
    assert_eq!(
        (op.token_env.as_str(), op.header.as_str()),
        ("TEST_TOKEN", "x-test-token")
    );
    assert!(check(&src(PLAIN, "", HOME)).program.unwrap().config.operator.is_none());
    for bad in [
        "[operator]\ntoken_env = \"TEST_TOKEN\"\n",
        "[operator]\nheader = \"X-Test-Token\"\n",
        "[operator]\n",
        "[operator]\ntoken_env = \"test_token\"\nheader = \"X-Test-Token\"\n",
        "[operator]\ntoken_env = \"1TOKEN\"\nheader = \"X-Test-Token\"\n",
        "[operator]\ntoken_env = \"TEST-TOKEN\"\nheader = \"X-Test-Token\"\n",
        "[operator]\ntoken_env = \"\"\nheader = \"X-Test-Token\"\n",
        "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"Authorization\"\n",
        "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-\"\n",
        "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test Token\"\n",
        "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test:Token\"\n",
        "[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\nsecret = \"s\"\n",
        "[operator]\ntoken_env = 3\nheader = \"X-Test-Token\"\n",
    ] {
        let errs = errors(&format!("{PLAIN}{bad}"), "", HOME);
        assert!(
            !errs.is_empty() && errs.iter().all(|e| e.0 == "E0130"),
            "{bad} -> {errs:?}"
        );
    }
    // La correction d'une section incomplète montre la section entière.
    let errs = errors(&format!("{PLAIN}[operator]\ntoken_env = \"TEST_TOKEN\"\n"), "", HOME);
    assert!(
        errs[0].2.contains("token_env") && errs[0].2.contains("header"),
        "{errs:?}"
    );
    // Une configuration fautive ne fait pas en plus reprocher la règle.
    let errs = errors(
        &format!("{PLAIN}[operator]\ntoken_env = \"TEST_TOKEN\"\n"),
        "view all_out() as select o.id from outbox o limit 10; policy all_out: operator;",
        HOME,
    );
    assert!(errs.iter().all(|e| e.0 == "E0130"), "{errs:?}");
}

#[test]
fn the_operator_rule_needs_the_section() {
    let unit = "view all_out() as select o.id from outbox o limit 10; policy all_out: operator;";
    let errs = errors(PLAIN, unit, HOME);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "E0306");
    assert!(
        errs[0].2.contains("[operator]") && errs[0].2.contains("token_env") && errs[0].2.contains("header"),
        "{errs:?}"
    );
    assert!(codes(&with_op(), unit).is_empty());
    let action = "action wipe() as begin delete from outbox; end; policy wipe: operator;";
    assert_eq!(codes(PLAIN, action), ["E0306"]);
    assert!(codes(&with_op(), action).is_empty());
    // L'horloge n'existe qu'avec la section.
    let clock = "expose action clock_read as get \"/_test/clock\";";
    let errs = errors(PLAIN, clock, HOME);
    assert!(
        errs.len() == 1 && errs[0].0 == "E0306" && errs[0].2.contains("[operator]"),
        "{errs:?}"
    );
    assert!(codes(&with_op(), clock).is_empty());
}

#[test]
fn an_operator_unit_is_reached_by_expose_only() {
    let toml = with_op();
    // Par un `load`.
    let errs = errors(
        &toml,
        "view all_out() as select o.id from outbox o limit 10; policy all_out: operator;
         page \"/out\" () load out = all_out() render \"login.html\";",
        HOME,
    );
    assert!(
        errs.len() == 1 && errs[0].0 == "E0306" && errs[0].2.contains("expose view all_out"),
        "{errs:?}"
    );
    // Par un formulaire.
    let errs = errors(
        &toml,
        "action wipe() as begin delete from outbox; end; policy wipe: operator;",
        "<form lingot-action=\"wipe\"><button>ok</button></form>",
    );
    assert!(
        errs.len() == 1 && errs[0].0 == "E0306" && errs[0].2.contains("expose action wipe"),
        "{errs:?}"
    );
    // L'horloge non plus.
    let errs = errors(
        &toml,
        "",
        "<form lingot-action=\"clock_set\"><input name=\"now\"><button>ok</button></form>",
    );
    assert!(errs.len() == 1 && errs[0].0 == "E0306", "{errs:?}");
}

#[test]
fn expose_paths_and_methods() {
    let toml = with_op();
    let ops = "view all_out() as select o.id from outbox o limit 10; policy all_out: operator;
               action wipe() as begin delete from outbox; end; policy wipe: operator;";
    let one = |extra: &str| -> Vec<&'static str> { codes(&toml, &format!("{ops}\n{extra}")) };
    // Une unité `operator` s'expose partout, sauf sous les préfixes de Lingot.
    assert!(one("expose view all_out as get \"/_test/outbox\";").is_empty());
    assert!(one("expose view all_out as get \"/api/outbox\";").is_empty());
    assert!(one("expose view all_out as get \"/ops\";").is_empty());
    for path in ["/_action/wipe", "/_lingot/health", "/_lingot/x", "/static/x", "/static"] {
        assert_eq!(
            one(&format!("expose view all_out as get \"{path}\";")),
            ["E0601"],
            "{path}"
        );
        assert_eq!(
            one(&format!("expose action wipe as post \"{path}\";")),
            ["E0601"],
            "{path}"
        );
    }
    // Les autres gardent leur règle : `/api/`.
    assert_eq!(one("expose view my_bookings as get \"/_test/bookings\";"), ["E0601"]);
    assert_eq!(one("expose action book as put \"/book\";"), ["E0601"]);
    // Collision avec une page, quelle que soit la méthode.
    assert_eq!(one("expose view all_out as get \"/login\";"), ["E0602"]);
    assert_eq!(one("expose action wipe as delete \"/\";"), ["E0602"]);
    // Deux routes de même méthode et de même chemin.
    assert_eq!(
        one("expose action wipe as delete \"/_test/x\"; expose action wipe as delete \"/_test/x\";"),
        ["E0602"]
    );
    // Même chemin, méthodes différentes : permis.
    assert!(
        one("expose view all_out as get \"/_test/x\"; expose action wipe as delete \"/_test/x\"; expose action wipe as put \"/_test/x\"; expose action wipe as post \"/_test/x\";")
            .is_empty()
    );
    // `put` et `delete` pour toute action, pas pour une vue ; `get` pour une vue.
    assert!(one("expose action book as put \"/api/book\"; expose action book as delete \"/api/book\";").is_empty());
    assert_eq!(one("expose view all_out as put \"/_test/x\";"), ["E0603"]);
    assert_eq!(one("expose view my_bookings as delete \"/api/x\";"), ["E0603"]);
    assert_eq!(one("expose action wipe as get \"/_test/x\";"), ["E0603"]);
    assert_eq!(one("expose action book as get \"/api/book\";"), ["E0603"]);
    // L'horloge : `clock_read` en `get` seulement, `clock_set` en `put` ou `post`.
    assert!(
        one("expose action clock_read as get \"/_test/clock\"; expose action clock_set as put \"/_test/clock\"; expose action clock_set as post \"/_test/clock\";")
            .is_empty()
    );
    for bad in [
        "expose action clock_read as post \"/_test/clock\";",
        "expose action clock_read as put \"/_test/clock\";",
        "expose action clock_read as delete \"/_test/clock\";",
        "expose action clock_set as get \"/_test/clock\";",
        "expose action clock_set as delete \"/_test/clock\";",
        "expose action auth_login as put \"/api/login\";",
    ] {
        assert_eq!(one(bad), ["E0603"], "{bad}");
    }
    assert_eq!(one("expose action clock_set as put \"/_lingot/clock\";"), ["E0601"]);
    let p = program(&format!(
        "{ops}\nexpose action wipe as delete \"/_test/x\"; expose action book as put \"/api/book\";"
    ));
    let api: Vec<(Method, bool)> = p.apis.iter().map(|a| (a.method, a.operator)).collect();
    assert_eq!(api, [(Method::Delete, true), (Method::Put, false)]);
}

#[test]
fn the_clock_actions_are_built_in() {
    let toml = with_op();
    for name in ["clock_set", "clock_read"] {
        for rule in ["operator", "public", "authenticated"] {
            let errs = errors(&toml, &format!("policy {name}: {rule};"), HOME);
            assert!(
                errs.len() == 1 && errs[0].0 == "E0303" && errs[0].2.contains("remove this policy"),
                "{name} {rule} -> {errs:?}"
            );
        }
        // Le nom est réservé, avec ou sans section.
        for toml in [toml.as_str(), PLAIN] {
            let got = codes(
                toml,
                &format!(
                    "action {name}() as begin insert into outbox (kind, body) values ('a', 'b'); end; policy {name}: public;"
                ),
            );
            assert!(got.contains(&"E0207"), "{name} -> {got:?}");
        }
    }
    let p = program("");
    let set = &p.actions[p.action("clock_set").unwrap()];
    assert!(set.policy == Policy::Operator && set.params.len() == 1 && !set.params[0].required);
    let read = &p.actions[p.action("clock_read").unwrap()];
    assert!(read.policy == Policy::Operator && read.params.is_empty());
    let names = |a: &lingot_check::ir::Action| a.returns.iter().map(|r| r.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(set), ["now", "fixed"]);
    assert_eq!(names(read), ["now", "fixed"]);
    // Sans section : pas d'action d'horloge.
    let plain = check(&src(PLAIN, "", HOME)).program.unwrap();
    assert!(plain.action("clock_set").is_none() && plain.action("clock_read").is_none());
    // Le nombre d'actions déclarées ne compte pas les intégrées.
    assert_eq!((p.declared_actions(), plain.declared_actions()), (1, 1));
}

/// Les mêmes sources : acceptées avec `operator`, toujours refusées ailleurs.
#[test]
fn a_full_scan_is_allowed_for_the_operator_and_still_refused_elsewhere() {
    let toml = with_op();
    let cases: [(&str, &str); 7] = [
        ("view v() as select o.id from outbox o order by o.id limit 10;", "E0401"),
        (
            "view v() as select o.id from outbox o where o.sent_at <= now() limit 10;",
            "E0401",
        ),
        (
            "view v() as select b.id, o.kind from bookings b join outbox o on o.booking_id = b.id limit 10;",
            "E0401",
        ),
        ("action v() as begin delete from outbox; end;", "E0401"),
        ("action v() as begin update outbox set kind = 'x'; end;", "E0401"),
        (
            "action v() as begin update bookings set status = 'cancelled' where status = 'pending'; end;",
            "E0401",
        ),
        (
            "action v(n id) as begin delete from outbox where id = :n; end;",
            "E0305",
        ),
    ];
    for (unit, refused) in cases {
        assert!(
            codes(&toml, &format!("{unit} policy v: operator;")).is_empty(),
            "operator: {unit}"
        );
        for rule in ["authenticated", "session.user_id is not null"] {
            let got = codes(&toml, &format!("{unit} policy v: {rule};"));
            assert!(got.contains(&refused), "{rule}: {unit} -> {got:?}");
        }
    }
    // `public` reste soumis à la règle des parcours.
    let got = codes(
        &toml,
        "view v() as select o.id from outbox o order by o.id limit 10; policy v: public;",
    );
    assert_eq!(got, ["E0401"]);
    let got = codes(&toml, "action v() as begin delete from outbox; end; policy v: public;");
    assert_eq!(got, ["E0401"]);
    // La correction du `where` manquant dit quoi écrire.
    let errs = errors(
        &toml,
        "action v() as begin delete from outbox; end; policy v: authenticated;",
        HOME,
    );
    assert!(
        errs[0].2.contains("where") && errs[0].2.contains("operator"),
        "{errs:?}"
    );
    // Une vue `operator` garde l'obligation de borner son résultat.
    let got = codes(
        &toml,
        "view v() as select o.id from outbox o order by o.id; policy v: operator;",
    );
    assert!(!got.is_empty() && !got.contains(&"E0401"), "{got:?}");
    assert!(
        codes(
            &toml,
            "view v() as select o.id from outbox o order by o.id page 20; policy v: operator;"
        )
        .is_empty()
    );
    assert!(
        codes(
            &toml,
            "view v() returns one as select count(*) as n from outbox o; policy v: operator;"
        )
        .is_empty()
    );
}

#[test]
fn row_counts_are_ints_in_any_action() {
    let p = program(
        "action cancel(id id) as
         begin
           let n = update bookings set status = 'cancelled' where id = :id and owner = session.user_id;
           let m = delete from bookings where id = :id and owner = session.user_id;
           check :n + :m >= 0 else 'nothing';
           return :n as updated, :m as deleted;
         end;
         policy cancel: authenticated;",
    );
    let a = &p.actions[p.action("cancel").unwrap()];
    assert_eq!(
        a.returns,
        [
            ("updated".to_string(), lingot_check::ir::ColType::Int),
            ("deleted".to_string(), lingot_check::ir::ColType::Int)
        ]
    );
    assert!(matches!(&a.stmts[0], CStmt::Update { let_param: Some(_), .. }));
    assert!(matches!(&a.stmts[1], CStmt::Delete { let_param: Some(_), .. }));
    // Un nombre de lignes ne désigne pas une ligne : E0305 tient toujours.
    let got = codes(
        &with_op(),
        "action a(id id) as begin
           let n = update bookings set status = 'cancelled' where id = :id and owner = session.user_id;
           delete from bookings where id = :n;
         end; policy a: authenticated;",
    );
    assert!(!got.is_empty(), "{got:?}");
    // Le nom ne doit pas être pris.
    let got = codes(
        &with_op(),
        "action a(n id) as begin let n = delete from bookings where id = :n and owner = session.user_id; end; policy a: authenticated;",
    );
    assert_eq!(got, ["E0207"]);
}

#[test]
fn the_example_compiles_and_its_plan_uses_the_deduced_index() {
    let p = program(EXAMPLE);
    // Sans `[operator]`, l'exemple ne compile pas.
    assert!(codes(PLAIN, EXAMPLE).contains(&"E0306"));
    let bookings = &p.schema.tables[p.schema.table("bookings").unwrap()];
    let cols = |ix: &lingot_store::IndexDef| -> Vec<String> {
        ix.cols.iter().map(|c| bookings.cols[c.col].name.clone()).collect()
    };
    let run = &p.actions[p.action("run_jobs").unwrap()];
    let mut seen = 0;
    for stmt in &run.stmts {
        let query = match stmt {
            CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } => query,
            _ => continue,
        };
        seen += 1;
        let step = &query.steps[0];
        let Access::Range { index, eq, .. } = &step.access else {
            panic!("no index: {:?}", step.access)
        };
        assert_eq!(cols(&bookings.indexes[*index]), ["status", "created_at"]);
        assert_eq!(eq.len(), 1);
        assert!(step.unbounded, "no equality on a parameter: operator only");
    }
    assert_eq!(seen, 2);
    // `outbox` : aucun index ne sert, ordre de la clé primaire.
    let all = &p.views[p.view("outbox_all").unwrap()];
    assert!(matches!(all.query.steps[0].access, Access::Scan) && all.query.steps[0].unbounded);
    let clear = &p.actions[p.action("outbox_clear").unwrap()];
    assert!(
        matches!(&clear.stmts[0], CStmt::Delete { query, let_param: Some(_), .. } if matches!(query.steps[0].access, Access::Scan))
    );
    assert_eq!(p.schedules.len(), 1);
    assert_eq!(p.schedules[0].action, p.action("run_jobs").unwrap());
    assert_eq!(p.schedules[0].every_micros, 60_000_000);

    // `explain` le dit en clair.
    let e = explain(&p, "outbox_all").unwrap();
    let text = explain_text(&e);
    assert!(text.contains("Policy operator"), "{text}");
    assert!(
        text.contains("FullScan outbox in primary key order (full scan, operator only)"),
        "{text}"
    );
    assert!(explain_json(&e).contains("\"full_scan\":true"));
    // `access` aussi.
    let entries = access(&p);
    let entry = |name: &str| entries.iter().find(|e| e.name == name).unwrap();
    assert_eq!(entry("outbox_all").policy, "operator");
    assert_eq!(entry("outbox_all").scans, ["outbox in primary key order"]);
    assert_eq!(entry("outbox_clear").scans, ["outbox in primary key order"]);
    assert_eq!(entry("run_jobs").scans.len(), 1);
    assert!(
        entry("run_jobs").scans[0].starts_with("bookings using "),
        "{:?}",
        entry("run_jobs").scans
    );
    assert!(entry("my_bookings").scans.is_empty() && entry("clock_set").policy == "operator");
    let text = access_text(&p);
    assert!(
        text.contains("scans:  outbox in primary key order (full scan, operator only)"),
        "{text}"
    );
    assert!(access_json(&p).contains("\"scans\":[\"outbox in primary key order\"]"));
    // Rien de neuf dans les rapports d'une unité ordinaire.
    let plain = check(&src(PLAIN, "", HOME)).program.unwrap();
    assert!(!access_json(&plain).contains("scans") && !access_text(&plain).contains("scans"));
    let e = explain(&plain, "my_bookings").unwrap();
    assert!(!explain_json(&e).contains("full_scan") && !explain_text(&e).contains("operator"));
}

#[test]
fn schedule_declarations() {
    let toml = with_op();
    let job = "action job() as begin delete from outbox; end; policy job: operator;";
    let one = |extra: &str| errors(&toml, &format!("{job}\n{extra}"), HOME);
    assert!(one("schedule job every interval '1 second';").is_empty());
    assert!(one("schedule job every interval '1 day';").is_empty());
    assert!(one("schedule job every interval '24 hours';").is_empty());
    // Intervalle hors bornes.
    for bad in ["0 seconds", "2 days", "25 hours", "1441 minutes", "86401 seconds"] {
        let errs = one(&format!("schedule job every interval '{bad}';"));
        assert!(
            errs.len() == 1 && errs[0].0 == "E0604" && errs[0].2.contains("1 second") && errs[0].2.contains("1 day"),
            "{bad} -> {errs:?}"
        );
    }
    // Planifiée deux fois.
    let errs = one("schedule job every interval '1 minute'; schedule job every interval '2 minutes';");
    assert!(
        errs.len() == 1 && errs[0].0 == "E0604" && errs[0].1.contains("twice"),
        "{errs:?}"
    );
    // Pas `operator`.
    let errs = one("schedule book every interval '1 minute';");
    assert!(
        errs.len() == 1 && errs[0].0 == "E0604" && errs[0].2.contains("policy book: operator;"),
        "{errs:?}"
    );
    // Paramètre obligatoire ; un paramètre à défaut passe.
    let errs = one(
        "action purge(kind text) as begin delete from outbox where kind = :kind; end; policy purge: operator;
         schedule purge every interval '1 minute';",
    );
    assert!(
        errs.len() == 1 && errs[0].0 == "E0604" && errs[0].1.contains("required parameter `kind`"),
        "{errs:?}"
    );
    assert!(
        one("action purge(kind text = 'mail') as begin delete from outbox where kind = :kind; end; policy purge: operator;
             schedule purge every interval '1 minute';")
        .is_empty()
    );
    // Action intégrée, vue, inconnue.
    for name in ["clock_set", "clock_read", "auth_logout"] {
        let errs = one(&format!("schedule {name} every interval '1 minute';"));
        assert!(
            errs.len() == 1 && errs[0].0 == "E0604" && errs[0].1.contains("built-in"),
            "{name} -> {errs:?}"
        );
    }
    let errs = one("schedule my_bookings every interval '1 minute';");
    assert!(
        errs.len() == 1 && errs[0].0 == "E0604" && errs[0].1.contains("is a view"),
        "{errs:?}"
    );
    let errs = one("schedule nope every interval '1 minute';");
    assert!(errs.len() == 1 && errs[0].0 == "E0211", "{errs:?}");
}
