//! Rapport n° 35 du testeur (7 décembre 2026), tables d'autorité.
//!
//! H1 : une action `operator` que le code lance (suite `then`/`else` d'un
//! effet, action planifiée) n'est pas l'opérateur. Ses écritures dans une
//! colonne identifiante doivent mettre une valeur sûre ; un paramètre d'une
//! suite n'est sûr que si chaque `perform` lui passe une valeur sûre dans
//! l'action qui l'inscrit.
//!
//! M3 : quand une colonne n'est pas de confiance, l'erreur nomme la cause
//! première (l'écriture libre), pas l'écriture légitime écartée par
//! contrecoup, et sa correction, appliquée telle quelle, compile sans casser
//! l'invitation par le propriétaire.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r35\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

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
table requests (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null default session.user_id references auth_user(id) on delete cascade,
  done bool not null default false
);
table marks (
  id id primary key,
  owner id default session.user_id references auth_user(id) on delete cascade,
  team_id id references teams(id) on delete set null
);
page \"/login\" () render \"login.html\";

action new_team(name text) as
begin
  let t = insert into teams (name) values (:name) returning id;
  insert into seats (team_id, user_id) values (:t, session.user_id);
  return :t as id;
end;
policy new_team: authenticated;

-- Le propriétaire (un membre) invite.
action invite(team_id id, who id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :who) on conflict do nothing;
end;
policy invite: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);

-- La règle qui s'appuie sur la table d'autorité.
action edit(team_id id, title text) as
begin
  update docs set title = :title where team_id = :team_id;
end;
policy edit: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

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
        .unwrap_or_else(|| panic!("no E0305 on `edit`: {:#?}", res.errors))
        .clone()
}

/// Forme 1 du testeur : `perform` puis suite `then` qui inscrit un membre.
fn suite(kw: &str, policy: &str) -> String {
    format!(
        "effect notify(team_id id, uid id) as
  post \"http://127.0.0.1:9/join\"
  json (team_id => :team_id)
  retry 1
  {kw} joined(team_id => :team_id, uid => :uid);
action request_join(team_id id, who id) as
begin
  perform notify(team_id => :team_id, uid => :who);
end;
policy request_join: {policy};
action joined(team_id id, uid id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :uid) on conflict do nothing;
end;
policy joined: operator;"
    )
}

#[test]
fn a_suite_of_an_effect_does_not_launder_a_free_value() {
    for kw in ["then", "else"] {
        let e = refused(&suite(kw, "authenticated"));
        // L'erreur nomme l'écriture et le chemin d'invocation.
        for part in [
            "action `joined` (app.lingot:",
            "writes `:team_id` into `seats.team_id`",
            &format!("runs as the `{kw}` of effect `notify`, without the operator token"),
            "action `request_join` performs `notify` with `team_id => :team_id`, a value its policy `authenticated` does not control for `teams`",
        ] {
            assert!(e.message.contains(part), "{part}\n{e:?}");
        }
        assert!(
            e.fix.contains(
                "in action `request_join`, check the value it passes to `notify` as `team_id`: for example `policy request_join: exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id);`"
            ),
            "{e:?}"
        );
    }
    // La valeur suivie à travers l'appel : contrôlée dans l'action qui lance
    // l'effet, elle est sûre dans la suite.
    ok(&suite(
        "then",
        "exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id)",
    ));
    ok(&suite(
        "then",
        "exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id)",
    ));
    // Lancé par l'opérateur lui-même (jeton) : neutre, comme avant.
    ok(&suite("then", "operator"));
}

#[test]
fn a_suite_argument_that_is_not_a_parameter_of_the_effect_is_not_safe() {
    // Un littéral, une partie de la réponse : rien ne dit qu'ils désignent
    // une ligne de l'utilisateur.
    let lit = suite(
        "then",
        "exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id)",
    )
    .replace("then joined(team_id => :team_id,", "then joined(team_id => 1,");
    let e = refused(&lit);
    assert!(
        e.message
            .contains("receives a literal, a part of the response or its default"),
        "{e:?}"
    );
    // `null` est sûr.
    let null = "effect ping(team_id id) as
  post \"http://127.0.0.1:9/p\"
  json (team_id => :team_id)
  then marked(team_id => null);
action poke(team_id id) as
begin
  perform ping(team_id => :team_id);
end;
policy poke: authenticated;
action marked(team_id id = null) as
begin
  insert into marks (team_id) values (:team_id);
end;
policy marked: operator;
action mark_edit(team_id id, title text) as
begin
  update docs set title = :title where team_id = :team_id;
end;
policy mark_edit: exists (select 1 from marks k where k.team_id = :team_id and k.owner = session.user_id);";
    ok(null);
    // Le paramètre de l'effet, choisi librement par `poke` : refusé.
    let res = check(&app(
        &null.replace("then marked(team_id => null)", "then marked(team_id => :team_id)")
    ));
    assert!(
        res.errors.iter().any(|e| e.code == "E0305"
            && e.message.contains("action `mark_edit`")
            && e.message.contains("action `marked`")),
        "{:#?}",
        res.errors
    );
}

#[test]
fn a_suite_that_performs_again_is_followed_to_the_first_action() {
    // `request_join` (libre) → `relay` (suite, opérateur) → `joined` (suite).
    let chain = "effect first(team_id id, uid id) as
  post \"http://127.0.0.1:9/a\"
  json (team_id => :team_id)
  then relay(team_id => :team_id, uid => :uid);
effect second(team_id id, uid id) as
  post \"http://127.0.0.1:9/b\"
  json (team_id => :team_id)
  then joined(team_id => :team_id, uid => :uid);
action request_join(team_id id, who id) as
begin
  perform first(team_id => :team_id, uid => :who);
end;
policy request_join: POLICY;
action relay(team_id id, uid id) as
begin
  perform second(team_id => :team_id, uid => :uid);
end;
policy relay: operator;
action joined(team_id id, uid id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :uid) on conflict do nothing;
end;
policy joined: operator;";
    let e = refused(&chain.replace("POLICY", "authenticated"));
    assert!(e.message.contains("action `joined`"), "{e:?}");
    ok(&chain.replace(
        "POLICY",
        "exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id)",
    ));
}

/// Forme 2 du testeur : une action planifiée recopie une colonne que chacun
/// écrit.
const ASK: &str = "action ask(team_id id) as
begin
  insert into requests (team_id) values (:team_id);
end;
policy ask: POLICY;
action accept_all() as
begin
  insert into seats (team_id, user_id) select r.team_id, r.user_id from requests r where r.done = false on conflict do nothing;
  update requests set done = true where done = false;
end;
policy accept_all: operator;
schedule accept_all every interval '1 seconds';";

#[test]
fn a_scheduled_action_copies_only_a_trusted_column() {
    // Changement de règle délibéré du 7 décembre 2026 (rapport n° 36, H1
    // contourné) : sans utilisateur, une ligne choisie librement (`from
    // requests r`) n'est pas atteinte, quelle que soit la confiance de ses
    // colonnes. L'action planifiée est elle-même la cause : avant, l'erreur
    // nommait `ask`, et une colonne de confiance d'une ligne quelconque se
    // recopiait.
    let e = refused(&ASK.replace("POLICY", "authenticated"));
    for part in [
        "action `accept_all` (app.lingot:",
        "writes the value of `requests.team_id` into `seats.team_id`",
        "runs on its `schedule`, without the operator token",
        "the row of `requests` it reads is chosen freely",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    assert!(e.fix.contains("in action `accept_all` (scheduled)"), "{e:?}");
    // La colonne source de confiance ne suffit plus : la ligne `r` n'est
    // désignée par rien de sûr.
    let e = refused(&ASK.replace(
        "POLICY",
        "exists (select 1 from teams x where x.id = :team_id and x.owner = session.user_id)",
    ));
    assert!(
        e.message.contains("the row of `requests` it reads is chosen freely"),
        "{e:?}"
    );
    // Sans planification, appelée par le jeton seul : neutre, comme avant.
    let token = ASK.replace("POLICY", "authenticated").replace(
        "schedule accept_all every interval '1 seconds';",
        "expose action accept_all as post \"/ops/accept\";",
    );
    ok(&token);
}

#[test]
fn an_operator_action_called_by_the_token_and_by_the_code_is_judged_strictly() {
    // Paramètres d'une planification : leur défaut, appelée par le jeton :
    // ce qu'il passe. La règle stricte vaut : non sûrs.
    let both = "action adopt(team_id id = null) as
begin
  insert into marks (team_id) values (:team_id);
end;
policy adopt: operator;
expose action adopt as post \"/ops/adopt\";
action mark_edit(team_id id, title text) as
begin
  update docs set title = :title where team_id = :team_id;
end;
policy mark_edit: exists (select 1 from marks k where k.team_id = :team_id and k.owner = session.user_id);
SCHEDULE";
    ok(&both.replace("SCHEDULE", ""));
    let res = check(&app(
        &both.replace("SCHEDULE", "schedule adopt every interval '1 minutes';")
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains("action `mark_edit`"))
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(
        e.message.contains("action `adopt`") && e.message.contains("runs on its `schedule`"),
        "{e:?}"
    );
}

/// M3 : l'inscription publique écrit librement `seats.team_id`.
const JOIN_SIGNUP: &str = "action join_signup(email text, password text, t id) as
begin
  let uid = auth_signup(:email, :password);
  insert into seats (team_id, user_id) values (:t, :uid);
end;
policy join_signup: public;";

#[test]
fn the_error_names_the_root_write_and_its_fix_keeps_the_invitation() {
    let e = refused(JOIN_SIGNUP);
    // La cause première est nommée, avec sa ligne.
    assert!(e.message.contains("action `join_signup` (app.lingot:"), "{e:?}");
    assert!(
        e.message
            .contains("writes `:t` into `seats.team_id`, a value its policy `public` does not control for `teams`"),
        "{e:?}"
    );
    // La correction vise elle, jamais l'invitation du propriétaire.
    assert!(e.fix.starts_with("control every write of `seats.team_id`"), "{e:?}");
    assert!(e.fix.contains("in action `join_signup`"), "{e:?}");
    assert!(!e.fix.contains("in action `invite`"), "{e:?}");
    assert!(!e.fix.contains("policy invite:"), "{e:?}");
    // La correction appliquée telle quelle compile, l'invitation inchangée.
    let start = e.fix.find("`policy join_signup:").expect("an example") + 1;
    let rule = &e.fix[start..start + e.fix[start..].find('`').unwrap()];
    let fixed = JOIN_SIGNUP.replace("policy join_signup: public;", rule);
    assert_ne!(fixed, JOIN_SIGNUP);
    let p = ok(&fixed);
    let invite = p.actions.iter().find(|a| a.name == "invite").unwrap();
    assert_eq!(
        invite.policy_text,
        "exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id)"
    );
    // Chaque erreur de l'application nomme la cause, aucune ne propose de
    // toucher à `invite`.
    let res = check(&app(JOIN_SIGNUP));
    for e in res.errors.iter().filter(|e| e.code == "E0305") {
        assert!(e.message.contains("action `join_signup`"), "{e:?}");
        assert!(!e.fix.contains("in action `invite`"), "{e:?}");
    }
}

#[test]
fn every_write_that_makes_a_column_untrusted_is_named() {
    // Deux écritures libres de `seats.team_id` : les deux sont nommées.
    let two = "action enter(team_id id) as
begin
  insert into seats (team_id, user_id) values (:team_id, session.user_id) on conflict do nothing;
end;
policy enter: authenticated;
action enter_again(team_id id) as
begin
  insert into seats (team_id, user_id) values (:team_id, session.user_id) on conflict do nothing;
end;
policy enter_again: authenticated;";
    let e = refused(two);
    assert!(e.message.contains("action `enter` (app.lingot:"), "{e:?}");
    assert!(e.message.contains("action `enter_again` (app.lingot:"), "{e:?}");
    assert!(
        e.fix.contains("in action `enter`,") && e.fix.contains("in action `enter_again`,"),
        "{e:?}"
    );
}
