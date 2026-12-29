//! Rapport n° 67 (13 décembre 2026).
//!
//! M2 : une colonne de compte *libre* (un `update` y met un compte sous
//! `unscoped`, sans rôle global prouvé) ne couvre plus, par la forme (A),
//! l'écriture d'une colonne identifiante ni l'émission d'un jeton. Avant, un
//! compte prenait le dossier d'un autre et l'ancien référent recevait 403.
//!
//! M1 : la note « pair » ne vise plus une règle « le propriétaire, `or` un
//! rôle plus élevé », et sa ligne de silence compile telle quelle.
//!
//! Puis les mineurs : la preuve du rôle nomme l'action qui fixe le mot de
//! passe d'un autre, `max_bytes` sous 1 Mio, `max_bytes` en double, index
//! sur une colonne relevée, table fille, jeton rejoué sous `unscoped`.

use lingot_check::{SourceSet, check, report};

const TOML: &str = "name = \"r67\"\n[data]\npath = \"data/r.redb\"\n";

fn app(source: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source.to_string())],
        ..Default::default()
    }
}

fn ok(source: &str) -> lingot_check::ir::Program {
    let r = check(&app(source));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// Les erreurs : (code, message, correction).
fn errors(source: &str) -> Vec<(String, String, String)> {
    check(&app(source))
        .errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

fn notes(p: &lingot_check::ir::Program) -> Vec<String> {
    report::unneeded_unguarded_notes(p)
}

fn peer_notes(p: &lingot_check::ir::Program) -> Vec<String> {
    notes(p)
        .into_iter()
        .filter(|n| n.contains("does not separate its holders"))
        .collect()
}

/// La recette `lingot://recettes/roles`, prise dans le fichier que sert le
/// MCP : `blocks` premiers blocs `sql` (1 : sans l'invitation ; 2 : entière).
fn recipe(blocks: usize) -> String {
    let text = include_str!("../../lingot-mcp/resources/recettes/roles.md");
    let all: Vec<&str> = text
        .split("```sql\n")
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0))
        .collect();
    assert!(all.len() >= 2, "{}", all.len());
    all[..blocks].join("\n")
}

// --- M2 : la colonne libre ------------------------------------------------

/// La source du testeur (`essais/testeur-67/preD.lingot`).
const CASES: &str = "
table cases (
  id id primary key,
  staff_id id references auth_user(id) on delete set null,
  client_id id references auth_user(id) on delete set null,
  title text not null,
  k2 text, k2_until timestamp,
  unique (k2)
);
predicate manages(case_id id) as exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action rename_case(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy rename_case: manages(:case_id);
action claim(case_id id) as begin update cases set client_id = session.user_id where id = :case_id; end;
policy claim: authenticated unscoped (cases);
";

#[test]
fn the_attack_of_the_report_is_refused() {
    // `client2` appelait `claim` (déclarée `unscoped`), puis `promote` :
    // `staff_id = session.user_id` par (A) sur `client_id`, et `staff_id`
    // restait une preuve. Le dossier changeait de référent.
    let errs = errors(&format!(
        "{CASES}
action promote() as begin update cases set staff_id = session.user_id where client_id = session.user_id; end;
policy promote: authenticated;"
    ));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let (code, msg, fix) = &errs[0];
    assert_eq!(code, "E0305");
    assert!(
        msg.starts_with("action `promote` updates rows of `cases` that its policy `authenticated` does not control"),
        "{msg}"
    );
    assert!(msg.contains("`cases.client_id`"), "{msg}");
    assert!(
        msg.contains("action `claim` (app.lingot:") && msg.contains("under `unscoped (cases)`"),
        "{msg}"
    );
    assert!(fix.contains("in action `claim`"), "{fix}");
}

#[test]
fn a_free_column_still_covers_what_the_exemption_declared() {
    // Renommer, supprimer, s'en aller : c'est ce que `claim` a déclaré
    // (chacun s'inscrit). Aucune preuve n'y est fabriquée.
    let p = ok(&format!(
        "{CASES}
action retitle(title text) as begin update cases set title = :title where client_id = session.user_id; end;
policy retitle: authenticated;
action drop_mine() as begin delete from cases where client_id = session.user_id; end;
policy drop_mine: authenticated;
action leave() as begin update cases set client_id = null where client_id = session.user_id; end;
policy leave: authenticated;"
    ));
    // `staff_id` reste une preuve, `client_id` non.
    let col = |n: &str| {
        p.authority
            .iter()
            .find(|a| a.table == "cases" && a.column == n)
            .map(|a| a.trusted)
    };
    assert_eq!(col("staff_id"), Some(true));
    assert_eq!(col("client_id"), Some(false));
}

#[test]
fn a_free_column_does_not_cover_another_identifying_column() {
    // Toute colonne identifiante, pas seulement `staff_id = session.user_id` :
    // vider `staff_id` évince le référent.
    for set in ["staff_id = session.user_id", "staff_id = null"] {
        let errs = errors(&format!(
            "{CASES}
action promote() as begin update cases set {set} where client_id = session.user_id; end;
policy promote: authenticated;"
        ));
        assert_eq!(errs.len(), 1, "{set}: {errs:#?}");
        assert_eq!(errs[0].0, "E0305", "{set}");
    }
}

#[test]
fn a_token_issued_through_a_free_column_is_not_proven() {
    // `[d2]` du rapport : la même chaîne avec un jeton. L'émetteur ne
    // « contrôle » la ligne que par une colonne où chacun s'inscrit.
    let errs = errors(&format!(
        "{CASES}
action issue() as begin
  let t = random_token();
  update cases set k2 = :t, k2_until = now() + interval '1 day' where client_id = session.user_id;
  return :t as token;
end;
policy issue: authenticated;
action take(token text) as begin
  update cases set staff_id = session.user_id, k2 = null, k2_until = null where k2 = :token and k2_until > now();
end;
policy take: authenticated;"
    ));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let (code, msg, fix) = &errs[0];
    assert_eq!(code, "E0305");
    assert!(msg.starts_with("action `take` updates rows of `cases`"), "{msg}");
    assert!(
        msg.contains("action `issue` issues the token of `cases.k2` on a row its policy does not control"),
        "{msg}"
    );
    assert!(
        fix.starts_with("make the policy of `issue` control the row it updates"),
        "{fix}"
    );
}

#[test]
fn an_exemption_on_the_second_write_takes_the_proof_away() {
    // `promote` déclarée `unscoped (cases)` : elle compile, mais ce qu'elle
    // écrit n'est plus une preuve, et `rename_case` est refusée.
    let errs = errors(&format!(
        "{CASES}
action promote() as begin update cases set staff_id = session.user_id where client_id = session.user_id; end;
policy promote: authenticated unscoped (cases);"
    ));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].0, "E0305");
    assert!(
        errs[0].1.starts_with("action `rename_case` updates rows of `cases`"),
        "{}",
        errs[0].1
    );
    assert!(errs[0].1.contains("`cases.staff_id` is not trusted"), "{}", errs[0].1);
}

#[test]
fn a_column_filled_under_a_proven_role_is_not_free() {
    // Le personnel rattache un client : la règle exige le rôle, la colonne
    // n'est pas libre et (A) vaut toujours pour le client.
    let p = ok(&format!(
        "{}
action attach(case_id id) as begin update cases set client_id = session.user_id where id = :case_id; end;
policy attach: is_staff() unscoped (cases);
action swap() as begin update cases set title = 'seen' where client_id = session.user_id; end;
policy swap: authenticated;",
        recipe(1)
    ));
    assert!(
        p.authority
            .iter()
            .any(|a| a.table == "cases" && a.column == "staff_id" && a.trusted)
    );
}

// --- M1 : la note « pair » ------------------------------------------------

const OPEN_CASE: &str = "
action open_case(title text) as begin insert into cases (staff_id, title) values (session.user_id, :title); end;
policy open_case: is_admin();
";

#[test]
fn the_recipe_gets_no_note_when_an_administrator_opens_a_case() {
    // `rename_case` et `invite` ont pour règle `can_manage` : le référent,
    // `or is_admin()`. C'est la forme que la note conseille ; elle les
    // accusait dès qu'un administrateur s'inscrivait dans `staff_id`.
    let p = ok(&format!("{}{OPEN_CASE}", recipe(2)));
    assert_eq!(peer_notes(&p), Vec::<String>::new());
    assert_eq!(p.token_writes.len(), 1, "{:?}", p.token_writes);
}

#[test]
fn a_role_that_is_not_above_the_owners_is_still_noted() {
    // `or is_staff()` : le personnel passe la branche du rôle et écrit les
    // dossiers de ses pairs, branche propriétaire ou non.
    let p = ok(&format!(
        "{}
action x(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy x: can_manage(:case_id) or is_staff();",
        recipe(1)
    ));
    let n = peer_notes(&p);
    assert_eq!(n.len(), 1, "{n:#?}");
    assert!(n[0].starts_with("action `x` (app.lingot:"), "{}", n[0]);
}

#[test]
fn the_silence_line_of_the_note_compiles_as_written() {
    // L'émission d'un jeton sous une règle à branche propriétaire reçoit la
    // note ; la ligne proposée, recopiée telle quelle, fait taire la note et
    // ne retire pas la preuve du jeton (avant : E0305 sur `join_case`).
    let source = format!("{}{OPEN_CASE}", recipe(2)).replace(
        "policy invite: can_manage(:case_id);",
        "policy invite: can_manage(:case_id) or is_staff();",
    );
    let p = ok(&source);
    let n = peer_notes(&p);
    assert_eq!(n.len(), 1, "{n:#?}");
    assert!(n[0].starts_with("action `invite` (app.lingot:"), "{}", n[0]);
    // Le texte proposé : « say so: `policy invite: ... unscoped (cases);` ».
    let line = n[0]
        .rsplit_once("say so: `")
        .and_then(|x| x.1.strip_suffix('`'))
        .expect("the silence line");
    assert_eq!(
        line,
        "policy invite: (can_manage(:case_id) or is_staff()) unscoped (cases);"
    );
    let silenced = source.replace("policy invite: can_manage(:case_id) or is_staff();", line);
    assert_ne!(silenced, source);
    let p = ok(&silenced);
    assert_eq!(peer_notes(&p), Vec::<String>::new());
    // Le jeton reste prouvé, `join_case` sans dérogation.
    assert_eq!(p.token_writes.len(), 1, "{:?}", p.token_writes);
    assert_eq!(p.token_writes[0].1, ["join_case"]);
    assert!(
        p.authority
            .iter()
            .any(|a| a.table == "cases" && a.column == "client_id" && a.trusted)
    );
}

#[test]
fn the_silence_line_under_the_role_alone_compiles_too() {
    let source = format!("{}{OPEN_CASE}", recipe(2))
        .replace("policy invite: can_manage(:case_id);", "policy invite: is_staff();");
    let p = ok(&source);
    let n = peer_notes(&p);
    assert_eq!(n.len(), 1, "{n:#?}");
    let line = n[0]
        .rsplit_once("say so: `")
        .and_then(|x| x.1.strip_suffix('`'))
        .unwrap();
    let p = ok(&source.replace("policy invite: is_staff();", line));
    assert_eq!(peer_notes(&p), Vec::<String>::new());
    assert_eq!(p.token_writes.len(), 1);
}

// --- m8 : table fille -----------------------------------------------------

const NOTES: &str = "
table notes (id id primary key, case_id id not null references cases(id) on delete cascade, body text not null);
action add_note(case_id id, body text) as begin insert into notes (case_id, body) values (:case_id, :body); end;
policy add_note: can_manage(:case_id);
";

#[test]
fn a_row_attached_to_the_row_of_a_peer_is_noted() {
    let p = ok(&format!(
        "{}{NOTES}
action del_note(id id) as begin delete from notes where id = :id; end;
policy del_note: is_staff();",
        recipe(1)
    ));
    let n = peer_notes(&p);
    assert_eq!(n.len(), 1, "{n:#?}");
    assert!(
        n[0].contains("deletes rows of `notes` under the global role `profiles.role in ('staff', 'admin')` alone"),
        "{}",
        n[0]
    );
    assert!(
        n[0].contains("`notes.case_id` attaches them to a row of `cases`, whose `cases.staff_id` names accounts that hold this role"),
        "{}",
        n[0]
    );
    // La règle proposée compile et fait taire la note.
    let rule = "policy del_note: exists (select 1 from notes y join cases x on x.id = y.case_id where y.id = :id and x.staff_id = session.user_id);";
    assert!(n[0].contains(&format!("`{rule}`")), "{}", n[0]);
    let p = ok(&format!(
        "{}{NOTES}
action del_note(id id) as begin delete from notes where id = :id; end;
{rule}",
        recipe(1)
    ));
    assert_eq!(peer_notes(&p), Vec::<String>::new());
}

#[test]
fn the_administrator_above_the_owners_gets_no_note_on_a_child_table() {
    let p = ok(&format!(
        "{}{NOTES}
action del_note(id id) as begin delete from notes where id = :id; end;
policy del_note: is_admin();",
        recipe(1)
    ));
    assert_eq!(peer_notes(&p), Vec::<String>::new());
}

// --- m1 : la preuve du rôle dit par où on l'atteint -------------------------

#[test]
fn the_proof_of_a_role_names_the_action_that_sets_the_password_of_another() {
    let plain = ok(&recipe(1));
    let text = report::access_text(&plain);
    assert!(
        text.contains(
            "global role proven: profiles.role = 'admin' (no action lets a user reach it without holding it;"
        ),
        "{text}"
    );
    let p = ok(&format!(
        "{}
action pw(u id, password text) as begin auth_set_password(:u, :password); end;
policy pw: authenticated unscoped (auth_user);
action admin_pw(u id, password text) as begin auth_set_password(:u, :password); end;
policy admin_pw: is_admin() unscoped (auth_user);",
        recipe(1)
    ));
    let text = report::access_text(&p);
    assert!(!text.contains("no action lets a user reach it"), "{text}");
    // `pw` seule : `admin_pw` exige déjà le rôle.
    assert!(
        text.contains("global role proven: profiles.role = 'admin' (no action writes it without holding it, BUT `pw` sets the password of any account under `unscoped (auth_user)`: whoever may call it signs in as a holder;"),
        "{text}"
    );
    let line = report::global_roles_line(&p).unwrap();
    assert!(
        line.contains("reached without the role through `pw`, which sets the password of any account"),
        "{line}"
    );
    assert_eq!(report::password_takers(&p, "profiles.role = 'admin'"), ["pw"]);
}

// --- m9 : le jeton rejoué sous `unscoped` -----------------------------------

#[test]
fn a_token_replayed_under_an_exemption_is_not_single_use() {
    let errs = errors(&format!(
        "{}
action old_join(token text) as begin update cases set client_id = session.user_id where invite = :token; end;
policy old_join: authenticated unscoped (cases);",
        recipe(2)
    ));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let (code, msg, fix) = &errs[0];
    assert_eq!(code, "E0305");
    assert!(msg.starts_with("action `join_case` updates rows of `cases`"), "{msg}");
    assert!(
        msg.contains("action `old_join` names a row by `cases.invite` under `unscoped (cases)` without consuming the token: the same link works again there, so the token is not single use"),
        "{msg}"
    );
    assert!(fix.starts_with("in `old_join`, consume and bound the token"), "{fix}");
    // Consommé et borné, sans dérogation : les deux actions sont couvertes.
    let p = ok(&format!(
        "{}
action old_join(token text) as begin
  update cases set client_id = session.user_id, invite = null where invite = :token and invite_until > now();
end;
policy old_join: authenticated;",
        recipe(2)
    ));
    assert_eq!(p.token_writes.len(), 1);
    assert_eq!(p.token_writes[0].1.len(), 2, "{:?}", p.token_writes);
}

// --- m2, m5, m6 : `max_bytes` ----------------------------------------------

#[test]
fn max_bytes_under_the_default_opens_the_request_body() {
    // Une colonne `text` garde 1 Mio, une requête en porte 64 Kio :
    // `max_bytes 262144` était refusé (« does not raise anything »), et la
    // seule sortie ouvrait un corps de 3 Mio.
    let p = ok("
table docs (id id primary key, body text max_bytes 262144, plain text);
action put(body text) as begin insert into docs (body) values (:body); end;
policy put: public;
action put_plain(plain text) as begin insert into docs (plain) values (:plain); end;
policy put_plain: public;");
    let act = |n: &str| p.actions.iter().find(|a| a.name == n).unwrap();
    assert_eq!(act("put").body_bytes(&p.schema), 65_536 + 3 * 262_144);
    // Sans déclaration, le corps ne s'ouvre pas : 64 Kio pour un anonyme.
    assert_eq!(act("put_plain").body_bytes(&p.schema), 65_536);
    assert!(report::access_text(&p).contains("docs.body max_bytes = 262144"));
}

#[test]
fn max_bytes_that_a_request_already_carries_is_refused() {
    for n in ["0", "65536"] {
        let errs = errors(&format!("table docs (id id primary key, body text max_bytes {n});"));
        assert_eq!(errs.len(), 1, "{errs:#?}");
        let (code, msg, fix) = &errs[0];
        assert_eq!(code, "E0209");
        assert_eq!(
            msg,
            &format!(
                "`max_bytes {n}` on column `body` opens nothing: the body of a request already carries 65536 bytes"
            )
        );
        assert!(fix.contains("a number between 65537 and 16777216"), "{fix}");
    }
    ok("table docs (id id primary key, body text max_bytes 65537);");
    ok("table docs (id id primary key, body text max_bytes 1048576);");
}

#[test]
fn max_bytes_written_twice_is_refused() {
    let errs = errors("table docs (id id primary key, body text max_bytes 4194304 max_bytes 8388608);");
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].0, "E0209");
    assert_eq!(errs[0].1, "`max_bytes` is written twice on column `body`");
    assert!(errs[0].2.contains("keep one `max_bytes <n>`"), "{}", errs[0].2);
}

#[test]
fn a_parameter_inside_the_computed_value_opens_the_body_too() {
    // m4 : `trim(:body)` suit la limite de la colonne, le corps aussi. Un
    // `let` reste à 64 Kio : depuis le 29 décembre 2026 (21e21aa, retour de
    // Notes v0.3), le paramètre qu'il lit ouvre le corps de cette borne.
    let p = ok("
table docs (id id primary key, body text max_bytes 4194304);
action put(body text) as begin insert into docs (body) values (trim(:body) || '!'); end;
policy put: public;
action put_let(body text) as begin let b = trim(:body); insert into docs (body) values (:b); end;
policy put_let: public;");
    let act = |n: &str| p.actions.iter().find(|a| a.name == n).unwrap();
    assert_eq!(act("put").body_bytes(&p.schema), 65_536 + 3 * 4_194_304);
    assert_eq!(act("put_let").body_bytes(&p.schema), 65_536 + 3 * 65_536);
}

#[test]
fn an_index_on_a_raised_column_is_noted_with_its_cost() {
    let p = ok("
table docs (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  body text max_bytes 16777216,
  unique (body)
);
view by_body() as select d.id, d.title from docs d where d.owner = session.user_id order by d.body, d.id limit 20;
policy by_body: authenticated;");
    let n: Vec<String> = notes(&p)
        .into_iter()
        .filter(|n| n.contains("enters each key"))
        .collect();
    assert_eq!(n.len(), 2, "{n:#?}");
    assert!(
        n.iter().any(|x| x.starts_with("table `docs` keeps an index on (body) (a `unique` constraint), and `docs.body` is raised to 16777216 bytes by `max_bytes`")),
        "{n:#?}"
    );
    assert!(
        n.iter()
            .any(|x| x.contains("index on (owner, body) (deduced from the `where` and `order by`")),
        "{n:#?}"
    );
    assert!(
        n[0].contains("a write holds the writer 0.8 s instead of 0.25 s"),
        "{}",
        n[0]
    );
    // Une colonne au défaut, ou déclarée sous le défaut : pas de note.
    let p =
        ok("table docs (id id primary key, body text max_bytes 262144, plain text, unique (body), unique (plain));");
    assert!(notes(&p).iter().all(|n| !n.contains("enters each key")));
}

// --- m10 : la révocation que la recette propose -----------------------------

#[test]
fn the_revocation_of_the_recipe_compiles_and_keeps_the_token_proven() {
    // Un lien survit à la perte de contrôle de son émetteur : l'action qui
    // change le référent l'efface. La forme écrite dans la recette.
    let text = include_str!("../../lingot-mcp/resources/recettes/roles.md");
    assert!(
        text.contains("`set staff_id = :s, invite = null, invite_until = null`"),
        "the recipe names the revocation"
    );
    let p = ok(&format!(
        "{}
action reassign(case_id id, s id) as begin
  update cases set staff_id = :s, invite = null, invite_until = null where id = :case_id;
end;
policy reassign: is_admin();",
        recipe(2)
    ));
    assert_eq!(p.token_writes.len(), 1, "{:?}", p.token_writes);
    assert_eq!(p.token_writes[0].1, ["join_case"]);
}
