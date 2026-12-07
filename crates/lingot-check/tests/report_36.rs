//! Rapport n° 36 du testeur (7 décembre 2026), tables d'autorité.
//!
//! Principe : une valeur n'est sûre pour le domaine `D` que si elle est
//! atteinte depuis une racine sûre par des colonnes de confiance de domaine
//! `D`.
//!
//! - HA : une colonne `id` sans `references` ne désigne aucune ligne ; elle
//!   n'est jamais une valeur sûre pour un domaine.
//! - H1 contourné : dans une action lancée par le code, une ligne choisie
//!   librement n'est pas atteinte ; seule l'est une ligne désignée par un
//!   paramètre de suite sûr ou une clé créée, puis par des colonnes de
//!   confiance.
//! - MA : un `update` qui réattribue une ligne à un autre compte écarte la
//!   colonne de compte.
//! - MB : l'erreur d'une chaîne de suites nomme l'action qui a fait le
//!   premier `perform` avec la valeur libre ; sa correction compile.
//! - BB : le suivi des suites est linéaire.

use lingot_check::report::access_text;
use lingot_check::{SourceSet, check};
use std::time::{Duration, Instant};

const TOML: &str = "name = \"r36\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const BASE: &str = "
table teams (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table seats (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (team_id, user_id)
);
table docs (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  title text not null
);
page \"/login\" () render \"login.html\";

action new_team(name text) as
begin
  let t = insert into teams (name) values (:name) returning id;
  insert into seats (team_id, user_id) values (:t, session.user_id);
  return :t as id;
end;
policy new_team: authenticated;

action invite(team_id id, who id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :who) on conflict do nothing;
end;
policy invite: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);

action edit(team_id id, title text) as
begin
  update docs set title = :title where team_id = :team_id;
end;
policy edit: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

const OWNS: &str = "exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id)";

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

/// Refusé : la règle d'`edit`, qui s'appuie sur `seats`, ne tient plus.
#[track_caller]
fn refused(extra: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains("action `edit`"))
        .unwrap_or_else(|| panic!("no E0305 on `edit`: {extra}\n{:#?}", res.errors))
        .clone()
}

// ---------------------------------------------------------------- HA

const PINS: &str = "table pins (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  target id not null
);
action pin(t id) as
begin
  insert into pins (target) values (:t);
end;
policy pin: authenticated;";

#[test]
fn an_id_column_without_references_is_never_a_safe_value() {
    // Le cas du testeur : la ligne `p` est bien à l'utilisateur, mais
    // `pins.target` ne désigne rien.
    let join = "action join_pinned() as
begin
  insert into seats (team_id, user_id) select p.target, session.user_id from pins p where p.owner = session.user_id on conflict do nothing;
end;
policy join_pinned: authenticated;";
    let e = refused(&format!("{PINS}\n{join}"));
    for part in [
        "action `join_pinned` (app.lingot:",
        "writes the value of `pins.target` into `seats.team_id`",
        "`pins.target` has no `references`, so it designates no row of `teams`",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    assert!(
        e.fix.contains(
            "in action `join_pinned`, declare `target id references teams(id) on delete cascade` in `table pins`"
        ),
        "{e:?}"
    );
    // Les variantes : `coalesce`, une action planifiée.
    refused(&format!(
        "{PINS}\n{}",
        join.replace("select p.target,", "select coalesce(p.target, p.target),")
    ));
    refused(&format!(
        "{PINS}
action sweep() as
begin
  insert into seats (team_id, user_id) select p.target, p.owner from pins p on conflict do nothing;
end;
policy sweep: operator;
schedule sweep every interval '1 minutes';"
    ));
    // La correction appliquée : `references`, et une écriture contrôlée.
    let fixed = PINS
        .replace(
            "target id not null",
            "target id not null references teams(id) on delete cascade",
        )
        .replace(
            "policy pin: authenticated;",
            &format!("policy pin: {};", OWNS.replace(":team_id", ":t")),
        );
    let p = ok(&format!("{fixed}\n{join}"));
    let text = access_text(&p);
    assert!(text.contains("pins.target"), "{text}");
    assert!(!text.contains("not trusted: seats"), "{text}");
}

// ---------------------------------------------------------------- H1

/// Une suite qui recopie la clé d'une ligne désignée par son paramètre.
fn suite(kw: &str, policy: &str, select: &str) -> String {
    format!(
        "effect notify(team_id id, uid id) as
  post \"http://127.0.0.1:9/join\"
  json (team_id => :team_id)
  retry 1
  {kw} joined(team_id => :team_id, uid => :uid, resp => response.json);
action request_join(team_id id) as
begin
  perform notify(team_id => :team_id, uid => session.user_id);
end;
policy request_join: {policy};
action joined(team_id id, uid id, resp json = null) as
begin
  insert into seats (team_id, user_id) {select} on conflict do nothing;
end;
policy joined: operator;"
    )
}

const BY_KEY: &str = "select x.id, :uid from teams x where x.id = :team_id";

#[test]
fn a_launched_action_reaches_only_rows_designated_by_a_safe_value() {
    // `x.id` d'une ligne désignée par une valeur libre : refusé, `then` et
    // `else`.
    for kw in ["then", "else"] {
        let e = refused(&suite(kw, "authenticated", BY_KEY));
        for part in [
            "action `joined` (app.lingot:",
            "writes the value of `teams.id` into `seats.team_id`",
            &format!("runs as the `{kw}` of effect `notify`"),
            "the row of `teams` it reads is chosen freely",
        ] {
            assert!(e.message.contains(part), "{part}\n{e:?}");
        }
        // La correction ne pousse pas vers une autre recopie dangereuse.
        assert!(e.fix.contains("designated by such a value"), "{e:?}");
    }
    // La même ligne désignée par un paramètre contrôlé au `perform` : sûre.
    ok(&suite("then", OWNS, BY_KEY));
    // Une colonne de confiance d'une ligne désignée par la valeur sous un
    // autre domaine (`seats.id = :team_id`) : refusé même contrôlé.
    refused(&suite(
        "then",
        OWNS,
        "select m.team_id, :uid from seats m where m.id = :team_id",
    ));
    // La réponse du partenaire n'est jamais une racine sûre.
    refused(&suite(
        "then",
        OWNS,
        "select x.id, :uid from json_each(:resp, '/x') e join teams x on x.id = json_id(e.value, '/team_id')",
    ));
    // Par lots : même règle.
    refused(
        &suite(
            "then",
            "authenticated",
            &format!("{BY_KEY} on conflict do nothing in batches"),
        )
        .replace(
            "on conflict do nothing in batches on conflict do nothing",
            "on conflict do nothing in batches",
        ),
    );
}

/// La valeur transite par la table de l'effet : `r` est désignée par une
/// clé créée, `x` seulement par `r.team_id`.
fn through_table(ask_policy: &str) -> String {
    format!(
        "table requests (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null default session.user_id references auth_user(id) on delete cascade
);
effect ping(rid id) as
  post \"http://127.0.0.1:9/p\"
  json (rid => :rid)
  retry 1
  then accepted(rid => :rid);
action ask(team_id id) as
begin
  let r = insert into requests (team_id) values (:team_id) returning id;
  perform ping(rid => :r);
end;
policy ask: {ask_policy};
action accepted(rid id) as
begin
  insert into seats (team_id, user_id) select x.id, r.user_id from requests r join teams x on x.id = r.team_id where r.id = :rid on conflict do nothing;
end;
policy accepted: operator;"
    )
}

#[test]
fn a_row_reached_through_a_free_column_is_not_reached() {
    // `requests.team_id` écrit librement : `x` n'est pas atteinte.
    let e = refused(&through_table("authenticated"));
    assert!(e.message.contains("action `accepted` (app.lingot:"), "{e:?}");
    // Écrit sous une règle qui le contrôle : `r` (clé créée), puis `x` par
    // une colonne de confiance, sont atteintes.
    ok(&through_table(OWNS));
}

const ASK: &str = "table requests (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null default session.user_id references auth_user(id) on delete cascade,
  done bool not null default false
);
action ask(team_id id) as
begin
  insert into requests (team_id) values (:team_id);
end;
policy ask: authenticated;
action accept_all() as
begin
  insert into seats (team_id, user_id) select x.id, r.user_id from requests r join teams x on x.id = r.team_id where r.done = false on conflict do nothing;
  update requests set done = true where done = false;
end;
policy accept_all: operator;
schedule accept_all every interval '1 seconds';";

#[test]
fn a_scheduled_action_reaches_no_row_it_chooses_itself() {
    let e = refused(ASK);
    for part in [
        "action `accept_all` (app.lingot:",
        "writes the value of `teams.id` into `seats.team_id`",
        "runs on its `schedule`, without the operator token and without a user",
        "the row of `teams` it reads is chosen freely",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    // La correction ne propose plus de recopier une colonne de confiance
    // d'une ligne quelconque.
    assert!(
        e.fix.contains("in action `accept_all` (scheduled), do not write"),
        "{e:?}"
    );
    assert!(!e.fix.contains("or a trusted column\""), "{e:?}");
    // `lingot access` garde la colonne écrite hors de confiance, même sans
    // règle qui s'y appuie.
    let alone = ASK.to_string();
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{}\n{alone}",
                BASE.replace(
                    "policy edit: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);",
                    "policy edit: exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id);"
                )
                .replace(
                    "policy invite: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);",
                    "policy invite: exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id);"
                )
            ),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    let p = res.program.unwrap_or_else(|| panic!("{:#?}", res.errors));
    let text = access_text(&p);
    assert!(
        text.contains("not trusted: seats.team_id: action `accept_all`"),
        "{text}"
    );
}

// ---------------------------------------------------------------- MA

#[test]
fn an_update_that_gives_a_row_to_another_account_untrusts_the_column() {
    let take = "action take(team_id id, who id) as
begin
  update seats set user_id = :who where team_id = :team_id;
end;
policy take: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);";
    let e = refused(take);
    assert!(e.message.contains("action `take` (app.lingot:"), "{e:?}");
    assert!(
        e.message
            .contains("an `update` that gives a row to another account proves nothing"),
        "{e:?}"
    );
    assert!(e.fix.contains("in action `take`, do not reassign the row"), "{e:?}");
    // `session.user_id` reste admis ; `insert` ancré aussi (l'invitation).
    ok(&take.replace("set user_id = :who", "set user_id = session.user_id"));
}

// ---------------------------------------------------------------- MB

/// Chaîne de `n` suites : `start` lance `e1`, `a1` lance `e2`... `an`
/// inscrit un membre. `p` préfixe les noms.
fn chain_p(p: &str, n: usize, start_policy: &str, performs: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "action {p}start(team_id id) as begin {}end;\npolicy {p}start: {start_policy};\n",
        format!("perform {p}e1(team_id => :team_id, uid => session.user_id); ").repeat(performs)
    ));
    for i in 1..=n {
        s.push_str(&format!(
            "effect {p}e{i}(team_id id, uid id) as post \"http://127.0.0.1:9/s{i}\" json (team_id => :team_id) retry 1 then {p}a{i}(team_id => :team_id, uid => :uid);\n"
        ));
        let body = if i == n {
            "insert into seats (team_id, user_id) values (:team_id, :uid) on conflict do nothing; ".to_string()
        } else {
            format!("perform {p}e{}(team_id => :team_id, uid => :uid); ", i + 1).repeat(performs)
        };
        s.push_str(&format!(
            "action {p}a{i}(team_id id, uid id) as begin {body}end;\npolicy {p}a{i}: operator;\n"
        ));
    }
    s
}

fn chain(n: usize, start_policy: &str, performs: usize) -> String {
    chain_p("", n, start_policy, performs)
}

#[test]
fn a_chain_of_suites_blames_the_first_perform_and_its_fix_compiles() {
    for n in [2, 3, 7] {
        let src = chain(n, "authenticated", 1);
        let e = refused(&src);
        assert!(
            e.message.contains(
                "action `start` performs `e1` with `team_id => :team_id`, a value its policy `authenticated` does not control for `teams`"
            ),
            "{n}: {e:?}"
        );
        assert!(e.message.contains("passed on by action `a1`"), "{n}: {e:?}");
        assert!(
            e.fix.contains("in action `start`, check the value it passes to `e1`"),
            "{n}: {e:?}"
        );
        assert!(!e.fix.contains("policy a1:"), "{n}: {e:?}");
        // La correction appliquée telle quelle compile.
        let at = e.fix.find("`policy start:").expect("an example") + 1;
        let rule = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
        let fixed = src.replace("policy start: authenticated;", rule);
        assert_ne!(fixed, src);
        ok(&fixed);
    }
}

#[test]
fn a_chain_longer_than_the_depth_says_so() {
    // Contrôlée au départ : admise jusqu'à huit effets, refusée au-delà,
    // et l'erreur le dit.
    ok(&chain(8, OWNS, 1));
    let e = refused(&chain(9, OWNS, 1));
    assert!(
        e.message.contains(
            "comes through more than 8 effects that launch one another: Lingot follows a value through 8 at most"
        ),
        "{e:?}"
    );
    assert!(e.fix.contains("pass the value through at most 8 effects"), "{e:?}");
    assert!(!e.fix.contains("policy a"), "{e:?}");
}

// ---------------------------------------------------------------- BB

#[test]
fn following_suites_is_linear() {
    // La source du testeur : huit effets, dix `perform` par action (79 s
    // avant le correctif).
    let one = chain(8, OWNS, 10);
    assert!(one.len() > 5_000, "{}", one.len());
    let t = Instant::now();
    ok(&one);
    let bad = chain(8, "authenticated", 10);
    refused(&bad);
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    // Dix chaînes de même forme, noms distincts : une source dix fois plus
    // grande.
    let mut big = String::new();
    for k in 0..10 {
        big.push_str(&chain_p(&format!("k{k}"), 8, OWNS, 10));
    }
    assert!(big.len() > 50_000, "{}", big.len());
    let t = Instant::now();
    let res = check(&app(&big));
    assert!(res.errors.is_empty(), "{:#?}", &res.errors[..res.errors.len().min(2)]);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
