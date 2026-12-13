//! Jeton = capacité (13 décembre 2026) : une écriture dont la ligne est
//! désignée par un jeton prouvé est couverte sans `unscoped` (forme (T)
//! d'E0305, `tokens.rs`). Un essai d'acceptation, puis, pour chaque
//! condition de la preuve, l'essai de refus qui montre l'attaque qu'elle
//! ferme.

use lingot_check::{SourceSet, check, report};

const TOML: &str =
    "name = \"cap\"\n[data]\npath = \"data/c.redb\"\n[operator]\ntoken_env = \"CAP_OP\"\nheader = \"X-Op\"\n";

const ROLES: &str = "
enum role ('client', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'client',
  unique (user_id)
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate is_staff() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate can_manage(case_id id) as
  exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id) or is_admin();
action set_role(user_id id, role role) as begin
  update profiles set role = :role where user_id = :user_id;
end;
policy set_role: is_admin() unscoped (profiles);
action new_case(title text) as begin
  insert into cases (title) values (:title);
end;
policy new_case: is_staff();
";

const CASES: &str = "
table cases (
  id id primary key,
  staff_id id default session.user_id references auth_user(id) on delete set null,
  client_id id references auth_user(id) on delete set null,
  title text not null,
  invite text,
  invite_until timestamp,
  unique (invite)
);
";

const INVITE: &str = "
action invite(case_id id) as begin
  let token = random_token();
  let n = update cases set invite = :token, invite_until = now() + interval '7 days'
    where id = :case_id and client_id is null;
  check :n = 1 else 'already_joined' status 409;
  return :token as token;
end;
policy invite: can_manage(:case_id);
";

const JOIN: &str = "
action join_case(token text, email text, password text) as begin
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id) values (:uid);
  let n = update cases set client_id = :uid, invite = null, invite_until = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_token' status 404;
end;
policy join_case: public;
";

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

/// L'E0305 de `join_case` (ou de l'action nommée) : message et correction.
fn refused_in(source: &str, action: &str) -> (String, String) {
    let r = check(&app(source));
    let e = r
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains(&format!("action `{action}`")))
        .unwrap_or_else(|| panic!("no E0305 for `{action}`: {:#?}", r.errors));
    assert!(e.line > 0 && !e.fix.is_empty(), "{e:#?}");
    (e.message.clone(), e.fix.clone())
}

fn refused(source: &str) -> (String, String) {
    refused_in(source, "join_case")
}

fn base() -> String {
    format!("{ROLES}{CASES}{INVITE}{JOIN}")
}

// --- Acceptation -----------------------------------------------------------

#[test]
fn an_invitation_by_token_is_covered_without_unscoped() {
    let p = ok(&base());
    // `lingot access`, texte et JSON, nomme l'écriture couverte.
    assert_eq!(p.token_writes.len(), 1, "{:?}", p.token_writes);
    let (label, actions) = &p.token_writes[0];
    assert!(
        label.starts_with("cases.invite (random_token(), never read, single use, until cases.invite_until")
            && label.contains("issued by invite"),
        "{label}"
    );
    assert_eq!(actions, &["join_case"]);
    let text = report::access_text(&p);
    assert!(
        text.contains("token proven: cases.invite (") && text.contains("without an account: join_case"),
        "{text}"
    );
    let json = report::access_json(&p);
    assert!(
        json.contains("\"kind\":\"token\",\"proven\":true,\"actions\":[\"join_case\"]"),
        "{json}"
    );
    // Aucune dérogation dans l'application, hors celle du rôle donné.
    let unscoped: Vec<&str> = p
        .actions
        .iter()
        .filter(|a| !a.unscoped.is_empty())
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(unscoped, ["set_role"]);
}

#[test]
fn the_account_column_written_under_the_token_stays_a_proof() {
    // La deuxième dérogation du banc n° 3 : une action du client dont la
    // preuve passe par `cases.client_id`, colonne que l'inscription écrit.
    // Sous `unscoped (cases)`, la colonne n'était plus de confiance.
    let client = "
action client_title(case_id id, title text) as begin
  update cases set title = :title where id = :case_id;
end;
policy client_title: exists (select 1 from cases c where c.id = :case_id and c.client_id = session.user_id);
";
    ok(&format!("{}{client}", base()));
    // Avec la dérogation d'avant, la même action est refusée : c'est ce
    // que la preuve retire.
    let old = base().replace(
        "policy join_case: public;",
        "policy join_case: public unscoped (cases);",
    );
    let r = check(&app(&format!("{old}{client}")));
    assert!(
        r.errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.contains("client_title")),
        "{:#?}",
        r.errors
    );
}

#[test]
fn a_delete_consumes_the_token_too() {
    let join = "
action decline(token text) as begin
  delete from cases where invite = :token and invite_until >= now();
end;
policy decline: public;
";
    let p = ok(&format!("{ROLES}{CASES}{INVITE}{join}"));
    assert_eq!(p.token_writes[0].1, ["decline"]);
}

#[test]
fn a_view_may_test_the_token_and_say_that_one_waits() {
    // Égalité avec un paramètre déclaré (qui présente le jeton lit le
    // titre), et `is not null` (le référent voit qu'une invitation court).
    let views = "
view invited(token text) returns one as
  select c.title from cases c where c.invite = :token and c.invite_until > now();
policy invited: public;
view my_cases() as
  select c.id, c.title, c.invite is not null as waiting from cases c
  where c.staff_id = session.user_id order by c.id page 20;
policy my_cases: is_staff();
";
    let p = ok(&format!("{}{views}", base()));
    assert_eq!(p.token_writes.len(), 1);
}

#[test]
fn an_exemption_written_before_the_proof_still_compiles_with_a_note() {
    let old = base().replace(
        "policy join_case: public;",
        "policy join_case: public unscoped (cases);",
    );
    let p = ok(&old);
    assert!(p.token_writes.is_empty(), "{:?}", p.token_writes);
    let notes = report::unneeded_unguarded_notes(&p);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("action `join_case` declares `unscoped (cases)`")
                && n.contains("the token that names the row now covers its write")
                && n.contains("write `policy join_case: public;`")),
        "{notes:#?}"
    );
}

// --- 1. Désignation ---------------------------------------------------------

#[test]
fn a_row_found_by_the_token_in_a_let_is_not_covered_and_the_fix_gives_the_form() {
    // La forme de la recette d'avant : le jeton est lu dans un `let`, la
    // ligne écrite par son `id`. Entre les deux, rien ne lie l'écriture au
    // jeton ni ne le consomme : la forme prouvée est proposée.
    let join = "
action join_case(token text, email text, password text) as begin
  let c = select x.id from cases x where x.invite = :token and x.invite_until > now();
  check :c is not null else 'bad_token' status 404;
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id) values (:uid);
  update cases set client_id = :uid, invite = null, invite_until = null where id = :c;
end;
policy join_case: public;
";
    let (msg, fix) = refused(&format!("{ROLES}{CASES}{INVITE}{join}"));
    assert!(msg.contains("updates rows of `cases`"), "{msg}");
    assert!(
        fix.starts_with("the row is found by the token `:token` in a `let`")
            && fix.contains("update cases set ..., invite = null where invite = :token and <expiry column> > now()"),
        "{fix}"
    );
}

#[test]
fn a_token_that_is_not_a_declared_parameter_names_nothing() {
    // `:t` est lu dans une autre table que l'appelant choisit : ce n'est
    // pas lui qui présente le jeton.
    let join = "
table drafts (id id primary key, t text);
action join_case(draft id) as begin
  let t = select d.t from drafts d where d.id = :draft;
  update cases set client_id = session.user_id, invite = null where invite = :t and invite_until > now();
end;
policy join_case: authenticated;
";
    let (msg, _) = refused(&format!("{ROLES}{CASES}{INVITE}{join}"));
    assert!(!msg.contains("named by the token"), "{msg}");
}

// --- 2. Une valeur, une ligne -----------------------------------------------

#[test]
fn a_token_column_must_be_unique_by_itself() {
    // Sans `unique`, un même jeton posé sur plusieurs dossiers ouvrirait
    // tous ces dossiers à l'invité d'un seul.
    let src = base().replace("  unique (invite)\n", "  unique (invite, title)\n");
    let (msg, fix) = refused(&src);
    assert!(
        msg.contains("named by the token `invite = :token`") && msg.contains("is not `unique` by itself"),
        "{msg}"
    );
    assert!(fix.starts_with("declare `unique (invite)` in `table cases`"), "{fix}");
}

#[test]
fn a_token_column_has_no_default() {
    // Un défaut : chaque ligne naîtrait avec un jeton connu de tous.
    let src = base().replace("  invite text,\n", "  invite text default 'welcome',\n");
    let (msg, fix) = refused(&src);
    assert!(msg.contains("has a default value"), "{msg}");
    assert!(fix.starts_with("remove the `default` of `invite`"), "{fix}");
}

// --- 3. Source ---------------------------------------------------------------

#[test]
fn a_token_chosen_by_a_parameter_is_refused() {
    // Le référent (ou quiconque couvert) choisit `1234` : n'importe qui le
    // devine et prend le dossier.
    let plant = "
action plant(case_id id, t text) as begin
  update cases set invite = :t, invite_until = now() + interval '7 days' where id = :case_id;
end;
policy plant: can_manage(:case_id);
";
    let (msg, fix) = refused(&format!("{}{plant}", base()));
    assert!(
        msg.contains("action `plant` writes `cases.invite` from something else than a fresh `random_token()`"),
        "{msg}"
    );
    assert!(fix.contains("let t = random_token();"), "{fix}");
}

#[test]
fn a_short_code_is_not_a_token() {
    // Six chiffres : un million d'essais sur une action `public`.
    let src = base().replace("let token = random_token();", "let token = random_code(6);");
    let (msg, _) = refused(&src);
    assert!(
        msg.contains("from something else than a fresh `random_token()`"),
        "{msg}"
    );
}

#[test]
fn a_token_copied_from_another_column_or_computed_is_refused() {
    for set in ["invite = title", "invite = 'x' || title", "invite = lower(:token)"] {
        let src = base().replace("set invite = :token,", &format!("set {set},"));
        let (msg, _) = refused(&src);
        assert!(
            msg.contains("from something else than a fresh `random_token()`"),
            "{set}: {msg}"
        );
    }
}

#[test]
fn a_token_written_on_conflict_is_refused() {
    let up = "
table links (id id primary key, case_id id not null references cases(id) on delete cascade, invite text, unique (case_id), unique (invite), until timestamp);
action relink(case_id id) as begin
  let t = random_token();
  insert into links (case_id, invite, until) values (:case_id, :t, now())
    on conflict (case_id) do update set invite = excluded.invite;
end;
policy relink: can_manage(:case_id);
action use_link(token text) as begin
  delete from links where invite = :token and until > now();
end;
policy use_link: public;
";
    let (msg, _) = refused_in(&format!("{}{up}", base()), "use_link");
    assert!(msg.contains("in an `on conflict ... do update`"), "{msg}");
}

// --- 4. Émission contrôlée ---------------------------------------------------

#[test]
fn a_token_issued_under_unscoped_is_refused() {
    // Tout compte tirerait un jeton pour le dossier de son choix, puis s'y
    // inscrirait comme client.
    let src = base().replace(
        "policy invite: can_manage(:case_id);",
        "policy invite: authenticated unscoped (cases);",
    );
    let (msg, fix) = refused(&src);
    assert!(
        msg.contains("action `invite` issues the token of `cases.invite` under `unscoped (cases)`"),
        "{msg}"
    );
    assert!(fix.contains("remove `cases` from its `unscoped`"), "{fix}");
}

#[test]
fn a_token_issued_by_an_action_the_code_launches_is_refused() {
    // Une action planifiée n'a pas d'utilisateur : personne ne contrôle le
    // dossier qu'elle ouvre.
    let auto = "
action reopen() as begin
  let t = random_token();
  update cases set invite = :t, invite_until = now() + interval '1 day' where client_id is null limit 1;
end;
policy reopen: operator;
schedule reopen every interval '1 hour';
";
    let r = check(&app(&format!("{}{auto}", base())));
    // Selon la grammaire, l'action planifiée peut être refusée pour une
    // autre raison ; dans les deux cas `join_case` n'est pas couverte.
    assert!(
        r.errors.iter().any(|e| e.code != "E0305"
            || e.message
                .contains("launched by the code (`schedule`, `then`), issues the token")),
        "{:#?}",
        r.errors
    );
    assert!(!r.errors.is_empty());
}

// --- 5. Le jeton ne se copie pas --------------------------------------------

#[test]
fn a_token_kept_in_a_second_column_is_refused() {
    // Une copie dans `title`, que toute vue montre : le jeton fuit sans
    // que la colonne du jeton soit lue.
    let src = base().replace(
        "set invite = :token, invite_until",
        "set invite = :token, title = :token, invite_until",
    );
    let (msg, fix) = refused(&src);
    assert!(
        msg.contains("action `invite` uses the token `:token` of `cases.invite` elsewhere"),
        "{msg}"
    );
    assert!(fix.contains("return :token as ..."), "{fix}");
    // Dans une autre table, ou par un calcul intermédiaire.
    for extra in [
        "insert into profiles (user_id) values (session.user_id);\n  let copy = :token || '';",
        "check length(:token) > 0 else 'never';",
    ] {
        let src = base().replace(
            "return :token as token;",
            &format!("{extra}\n  return :token as token;"),
        );
        let (msg, _) = refused(&src);
        assert!(msg.contains("elsewhere than in `invite`"), "{extra}: {msg}");
    }
}

#[test]
fn a_token_sent_by_an_effect_is_covered_unless_the_effect_hands_it_on() {
    // L'invitation part par courriel : le jeton est un argument de
    // `perform`, et l'écriture reste couverte.
    let mail = |then: &str| {
        base().replace(
            "action invite(case_id id) as begin\n  let token = random_token();",
            "action invite(case_id id, email text) as begin\n  let token = random_token();\n  perform send_invite(to => :email, token => :token);",
        ) + &format!(
            "
table sent (id id primary key, addr text not null, what text not null default '');
effect send_invite(to text, token text) as
  post \"https://api.mail.example/v1/messages\"
  json (to => :to, token => :token)
  retry 3
  then mail_done({then});
action mail_done(to text, what text = '') as begin
  insert into sent (addr, what) values (:to, :what);
end;
policy mail_done: operator;
"
        )
    };
    let p = ok(&mail("to => :to"));
    assert_eq!(p.token_writes.len(), 1);
    // La suite de l'effet reçoit le jeton et l'écrit dans une table que
    // toute vue peut lire : une copie hors de la colonne prouvée.
    let (msg, fix) = refused(&mail("to => :to, what => :token"));
    assert!(
        msg.contains("action `invite` gives the token `:token` of `cases.invite` to effect `send_invite`, which hands it to action `mail_done`"),
        "{msg}"
    );
    assert!(
        fix.starts_with("in `effect send_invite`, do not pass `:token` to `then` or `else`"),
        "{fix}"
    );
}

// --- 6. Le jeton ne se lit pas ----------------------------------------------

/// Chaque lecture : une vue, sa règle, et ce que le message doit nommer.
#[test]
fn a_token_that_anything_reads_is_refused() {
    let reads: [(&str, &str); 9] = [
        // Projeté : qui ouvre la vue s'inscrit à la place de l'invité.
        (
            "view v(id id) returns one as select c.id, c.invite from cases c where c.id = :id and c.staff_id = session.user_id;
policy v: is_staff();",
            "view `v` reads it",
        ),
        // Trié : l'ordre des jetons.
        (
            "view v() as select c.id from cases c where c.staff_id = session.user_id order by c.invite limit 20;
policy v: is_staff();",
            "view `v` reads it",
        ),
        // Préfixe : le jeton se devine caractère par caractère.
        (
            "view v(p text) as select c.id from cases c where c.staff_id = session.user_id and starts_with(c.invite, :p) limit 20;
policy v: public;",
            "view `v` reads it",
        ),
        // Ordre : dichotomie.
        (
            "view v(p text) as select c.id from cases c where c.staff_id = session.user_id and c.invite < :p limit 20;
policy v: public;",
            "view `v` reads it",
        ),
        // Calcul sur le jeton.
        (
            "view v() as select c.id, length(c.invite) as n from cases c where c.staff_id = session.user_id limit 20;
policy v: is_staff();",
            "view `v` reads it",
        ),
        // Comparé à une colonne qu'un autre remplit.
        (
            "table guesses (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, g text);
view v() as select c.id from cases c join guesses g on g.owner = session.user_id where c.invite = g.g limit 20;
policy v: authenticated;",
            "view `v` reads it",
        ),
        // Dans une règle.
        (
            "view v() as select p.id from profiles p where p.user_id = session.user_id limit 1;
policy v: exists (select 1 from cases c where c.staff_id = session.user_id and lower(c.invite) = 'a');",
            "view `v` reads it",
        ),
        // Lu par une action, qui le rend.
        (
            "action peek(case_id id) as begin
  let t = select c.invite from cases c where c.id = :case_id;
  return :t as t;
end;
policy peek: can_manage(:case_id);",
            "action `peek` reads it",
        ),
        // Recopié par un `update`.
        (
            "action leak(case_id id) as begin
  update cases set title = coalesce(invite, '') where id = :case_id;
end;
policy leak: can_manage(:case_id);",
            "action `leak` reads it",
        ),
    ];
    for (unit, who) in reads {
        let r = check(&app(&format!("{}{unit}", base())));
        let e = r
            .errors
            .iter()
            .find(|e| e.code == "E0305" && e.message.contains("action `join_case`"))
            .unwrap_or_else(|| panic!("{unit}: {:#?}", r.errors));
        assert!(
            e.message.contains("`cases.invite` must never be read") && e.message.contains(who),
            "{unit}: {}",
            e.message
        );
        assert!(e.fix.contains("allowed: `invite = :param`"), "{}", e.fix);
    }
}

#[test]
fn a_token_is_never_kept_by_a_history() {
    // L'historique garde chaque valeur de la ligne, le jeton compris : une
    // vue d'historique le rendrait après usage. La règle existe (E0224) et
    // la preuve s'appuie sur elle : une table à jeton n'a pas d'historique.
    let src = base().replace("  unique (invite)\n);", "  unique (invite)\n) with history;");
    let r = check(&app(&src));
    assert!(
        r.errors.iter().any(|e| e.code == "E0224"
            && e.message
                .contains("writes a value from `random_token()` into `cases.invite`")),
        "{:#?}",
        r.errors
    );
}

#[test]
fn a_token_returned_by_returning_is_refused() {
    let unit = "
action open_case(title text) as begin
  let t = random_token();
  let back = insert into cases (title, invite, invite_until) values (:title, :t, now() + interval '1 day') returning invite;
  return :back as back;
end;
policy open_case: is_staff();
";
    let (msg, _) = refused(&format!("{}{unit}", base()));
    assert!(
        msg.contains("action `open_case` returns it by `returning invite`"),
        "{msg}"
    );
}

// --- 7. Usage unique ---------------------------------------------------------

#[test]
fn a_token_that_is_not_consumed_is_refused() {
    // Le lien resservirait : un second porteur du même lien (boîte aux
    // lettres partagée, historique du navigateur) prendrait le dossier.
    let src = base().replace(
        "set client_id = :uid, invite = null, invite_until = null",
        "set client_id = :uid",
    );
    let (msg, fix) = refused(&src);
    assert!(
        msg.contains("the token is not consumed, so the same link works again"),
        "{msg}"
    );
    assert!(
        fix.starts_with("add `invite = null` to the `set` of this `update`"),
        "{fix}"
    );
}

// --- 8. Échéance -------------------------------------------------------------

#[test]
fn a_token_without_expiry_is_refused() {
    // Un lien d'il y a trois ans, retrouvé dans une boîte aux lettres.
    let src = base().replace(
        "where invite = :token and invite_until > now();",
        "where invite = :token;",
    );
    let (msg, fix) = refused(&src);
    assert!(msg.contains("nothing ends the life of the token"), "{msg}");
    assert!(fix.starts_with("add `and <expiry> > now()` to the `where`"), "{fix}");
    // Une comparaison qui ne borne rien ne compte pas.
    for cond in [
        "invite_until < now()",
        "invite_until is not null",
        "(invite_until > now() or title = 'x')",
    ] {
        let src = base().replace("invite_until > now();", &format!("{cond};"));
        let (msg, _) = refused(&src);
        assert!(msg.contains("nothing ends the life of the token"), "{cond}: {msg}");
    }
}

#[test]
fn an_issue_that_does_not_set_the_expiry_is_refused() {
    // L'échéance d'une invitation précédente, restée dans la ligne,
    // garderait le nouveau jeton en vie.
    let src = base().replace(
        "set invite = :token, invite_until = now() + interval '7 days'",
        "set invite = :token",
    );
    let (msg, fix) = refused(&src);
    assert!(
        msg.contains("action `invite` issues the token without setting `invite_until`"),
        "{msg}"
    );
    assert!(fix.contains("invite_until = now() + interval '7 days'"), "{fix}");
}

// --- Ce qui ne change pas ----------------------------------------------------

#[test]
fn a_password_reset_by_token_still_needs_its_exemption() {
    // `auth_set_password` d'un compte trouvé par un jeton : hors de la
    // preuve, la dérogation reste exigée.
    let reset = "
table resets (id id primary key, user_id id not null references auth_user(id) on delete cascade, token text, until timestamp, unique (token));
action reset(token text, password text) as begin
  let u = select r.user_id from resets r where r.token = :token and r.until > now();
  check :u is not null else 'bad_token' status 404;
  auth_set_password(:u, :password);
end;
policy reset: public;
";
    let r = check(&app(&format!("{}{reset}", base())));
    assert!(
        r.errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.contains("sets the password")),
        "{:#?}",
        r.errors
    );
}
