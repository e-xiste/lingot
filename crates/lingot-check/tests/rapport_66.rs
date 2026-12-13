//! Rapport n° 66 (13 décembre 2026) : contre-essai du banc n° 3.
//!
//! M1 : un rôle global prouvé ne cloisonne pas ses porteurs entre eux.
//! `lingot check` nomme les rôles prouvés et note l'action qui, sous le rôle
//! seul, écrit une ligne dont une colonne de compte désigne des porteurs de
//! ce même rôle. Puis les mineurs : une erreur par cause, liste par action,
//! `random_code` nommé, `timestamp` comparé à une `date`, `download ... or`.

use lingot_check::{SourceSet, check, report};

const TOML: &str = "name = \"r66\"\n[data]\npath = \"data/r.redb\"\n";

const SCHEMA: &str = "
enum role ('client', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'client',
  unique (user_id)
);
table cases (
  id id primary key,
  staff_id id default session.user_id references auth_user(id) on delete set null,
  client_id id references auth_user(id) on delete set null,
  title text not null
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate is_staff() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate can_manage(case_id id) as
  exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id) or is_admin();
";

/// Le personnel ouvre ses dossiers ; le référent (ou l'administrateur) les
/// renomme : `cases.staff_id` est la preuve du référent.
const CASES: &str = "
action new_case(title text) as begin
  insert into cases (title) values (:title);
end;
policy new_case: is_staff();
action rename_case(case_id id, title text) as begin
  update cases set title = :title where id = :case_id;
end;
policy rename_case: can_manage(:case_id);
";

fn app(source: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source.to_string())],
        ..Default::default()
    }
}

fn ok(extra: &str) -> lingot_check::ir::Program {
    let r = check(&app(&format!("{SCHEMA}{extra}")));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// Les notes de `lingot check` qui parlent des porteurs d'un rôle.
fn peer_notes(p: &lingot_check::ir::Program) -> Vec<String> {
    report::unneeded_unguarded_notes(p)
        .into_iter()
        .filter(|n| n.contains("does not separate its holders"))
        .collect()
}

// --- M1 : le rôle global ne cloisonne pas ses porteurs --------------------

#[test]
fn a_holder_who_takes_over_the_row_of_another_holder_is_noted() {
    // Le cas du rapport : sous `is_staff()` seul, `staff2` renomme puis
    // s'approprie le dossier de `staff`. Tout compile (la règle le veut),
    // et chaque action reçoit une note, une seule.
    let p = ok(&format!(
        "{CASES}
action x(id id, title text) as begin
  update cases set title = :title where id = :id;
end;
policy x: is_staff();
action take(id id) as begin
  update cases set title = 'mine' where id = :id;
  update cases set staff_id = session.user_id where id = :id;
end;
policy take: is_staff();"
    ));
    let notes = peer_notes(&p);
    assert_eq!(notes.len(), 2, "{notes:#?}");
    let x = notes.iter().find(|n| n.starts_with("action `x` (app.lingot:")).unwrap();
    assert!(
        x.contains("updates rows of `cases` under the global role `profiles.role in ('staff', 'admin')` alone"),
        "{x}"
    );
    assert!(x.contains("`cases.staff_id` names accounts that hold this role"), "{x}");
    // Comment cloisonner, et comment la faire taire.
    assert!(
        x.contains("`policy x: exists (select 1 from cases x where x.id = :id and x.staff_id = session.user_id);`"),
        "{x}"
    );
    assert!(x.contains("`policy x: is_staff() unscoped (cases);`"), "{x}");
    let take = notes
        .iter()
        .find(|n| n.starts_with("action `take` (app.lingot:"))
        .unwrap();
    assert!(take.contains("updates rows of `cases`"), "{take}");
}

#[test]
fn taking_over_is_noted_even_when_no_other_action_fills_the_column() {
    // Personne n'inscrit de porteur dans `staff_id`, sauf l'action elle-même.
    let p = ok("
action rename_case(case_id id, title text) as begin
  update cases set title = :title where id = :case_id;
end;
policy rename_case: can_manage(:case_id);
action take(id id) as begin
  update cases set staff_id = session.user_id where id = :id;
end;
policy take: is_staff();");
    let notes = peer_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].contains("action `take`") && notes[0].contains("takes over rows of `cases`"));
}

#[test]
fn a_view_of_my_rows_kept_for_the_role_says_who_the_column_names() {
    // L'administrateur ouvre les dossiers (`staff_id = :staff`) : aucune
    // action n'inscrit un porteur. Mais `my_cases`, réservée au personnel,
    // lit « mes dossiers » : la colonne désigne le personnel, et `x` écrit
    // le dossier d'un collègue.
    let views = "
view my_cases() as select c.id, c.title from cases c where c.staff_id = session.user_id order by c.id limit 50;
policy my_cases: is_staff();
action rename_case(case_id id, title text) as begin
  update cases set title = :title where id = :case_id;
end;
policy rename_case: can_manage(:case_id);
";
    let p = ok(&format!(
        "{views}
action x(id id, title text) as begin
  update cases set title = :title where id = :id;
end;
policy x: is_staff();
action close_case(id id) as begin
  delete from cases where id = :id;
end;
policy close_case: is_admin();"
    ));
    let notes = peer_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("action `x` (app.lingot:"), "{}", notes[0]);
}

#[test]
fn ordinary_administration_is_not_noted() {
    // L'administrateur est au-dessus du personnel, pas son pair ; la branche
    // du référent cloisonne ; prendre un dossier sans référent ne prend rien
    // à personne ; une table sans colonne de compte n'a pas de pair.
    let p = ok(&format!(
        "{CASES}
table rates (id id primary key, cents int not null);
action close_case(id id) as begin
  delete from cases where id = :id;
end;
policy close_case: is_admin();
action claim(id id) as begin
  update cases set staff_id = session.user_id where id = :id and staff_id is null;
end;
policy claim: is_staff();
action set_rate(id id, cents int) as begin
  update rates set cents = :cents where id = :id;
end;
policy set_rate: is_staff();
action mine(id id, title text) as begin
  update cases set title = :title where id = :id and staff_id = session.user_id;
end;
policy mine: is_staff();
action set_role(user_id id, role role) as begin
  update profiles set role = :role where user_id = :user_id;
end;
policy set_role: is_admin() unscoped (profiles);"
    ));
    assert!(peer_notes(&p).is_empty(), "{:#?}", peer_notes(&p));
}

#[test]
fn a_column_no_rule_counts_on_separates_nobody() {
    // `staff_id` n'est la preuve de rien : tout le personnel écrit tout, et
    // c'est ce que l'application dit partout. Pas de note.
    let p = ok("
action new_case(title text) as begin
  insert into cases (title) values (:title);
end;
policy new_case: is_staff();
action x(id id, title text) as begin
  update cases set title = :title where id = :id;
end;
policy x: is_staff();");
    assert!(peer_notes(&p).is_empty(), "{:#?}", peer_notes(&p));
}

#[test]
fn a_column_that_names_clients_is_not_a_column_of_peers() {
    // `client_id` reçoit des comptes `client` : le personnel qui écrit le
    // dossier d'un client fait son travail.
    let p = ok("
predicate is_client() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');
action open_case(title text) as begin
  insert into cases (staff_id, client_id, title) values (null, session.user_id, :title);
end;
policy open_case: is_client();
action cancel(id id) as begin
  delete from cases where id = :id and client_id = session.user_id;
end;
policy cancel: authenticated;
action confirm(id id) as begin
  update cases set title = 'confirmed' where id = :id;
end;
policy confirm: exists (select 1 from cases c where c.id = :id and c.client_id = session.user_id) or is_staff();");
    assert!(peer_notes(&p).is_empty(), "{:#?}", peer_notes(&p));
}

#[test]
fn unscoped_says_it_is_meant_and_the_column_stays_a_proof() {
    // La forme de silence est celle qui existe : `unscoped (cases)`. Elle
    // n'est pas « inutile » (pas de note), `rename_case` compile toujours
    // (la colonne reste de confiance : le rôle contrôle déjà la ligne), et
    // `lingot access` range l'action sous « à relire d'abord ».
    let p = ok(&format!(
        "{CASES}
action take(id id) as begin
  update cases set staff_id = session.user_id where id = :id;
end;
policy take: is_staff() unscoped (cases);"
    ));
    let notes = report::unneeded_unguarded_notes(&p);
    assert!(notes.is_empty(), "{notes:#?}");
    let access = report::access_text(&p);
    let first = access.lines().take(3).collect::<Vec<_>>().join("\n");
    assert!(first.contains("review first") && first.contains("take"), "{first}");
    let trusted = access.lines().find(|l| l.trim_start().starts_with("trusted:")).unwrap();
    assert!(trusted.contains("cases.staff_id"), "{trusted}");
}

#[test]
fn an_exemption_that_silences_nothing_is_still_a_note() {
    // `unscoped (cases)` sous `is_admin()` : aucun pair, donc toujours la
    // note du banc n° 3 (« inutile »).
    let p = ok(&format!(
        "{CASES}
action close_case(id id) as begin
  delete from cases where id = :id;
end;
policy close_case: is_admin() unscoped (cases);"
    ));
    let notes = report::unneeded_unguarded_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(
        notes[0].contains("a proven global role now covers its writes"),
        "{}",
        notes[0]
    );
}

#[test]
fn check_names_the_proven_roles_and_access_json_lists_them() {
    let p = ok(&format!(
        "{CASES}
action close_case(id id) as begin
  delete from cases where id = :id;
end;
policy close_case: is_admin();"
    ));
    let line = report::global_roles_line(&p).expect("a line");
    assert!(
        line.starts_with(
            "global roles proven: profiles.role in ('staff', 'admin') (1 action), profiles.role = 'admin' (2 actions)"
        ),
        "{line}"
    );
    let json = report::access_json(&p);
    assert!(
        json.contains(
            "{\"name\":\"profiles.role = 'admin'\",\"kind\":\"global_role\",\"proven\":true,\"actions\":[\"rename_case\",\"close_case\"]}"
        ),
        "{json}"
    );
    assert!(
        report::access_text(&p).contains("(another holder's included)"),
        "{}",
        report::access_text(&p)
    );
    // Sans rôle prouvé : ni ligne, ni clé.
    let r = check(&app(
        "table notes (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, t text not null);
action add(t text) as begin insert into notes (t) values (:t); end;
policy add: authenticated;",
    ));
    let p = r.program.expect("a program");
    assert!(report::global_roles_line(&p).is_none());
    assert!(!report::access_json(&p).contains("global_role"));
}

// --- Mineurs : une erreur par cause ---------------------------------------

fn errors(extra: &str) -> Vec<(String, String)> {
    let r = check(&app(&format!("{SCHEMA}{extra}")));
    r.errors
        .iter()
        .map(|e| {
            assert!(!e.fix.is_empty(), "{e:#?}");
            assert_eq!(e.code, "E0305", "{e:#?}");
            (e.message.clone(), e.fix.clone())
        })
        .collect()
}

const CLOSE: &str = "
action close_case(id id) as begin
  delete from cases where id = :id;
end;
policy close_case: is_admin();
";

#[test]
fn a_role_written_by_a_parameter_under_authenticated_is_one_error() {
    // Avant : trois E0305 (l'écriture de `set_role`, la règle de
    // `close_case`, l'écriture de `close_case`) pour une seule cause et une
    // seule correction, la règle de `set_role`.
    let e = errors(&format!(
        "{CLOSE}
action set_role(user_id id, role role) as begin
  update profiles set role = :role where user_id = :user_id;
end;
policy set_role: authenticated;"
    ));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].0
            .starts_with("the policy `is_admin()` of action `close_case` tests the role"),
        "{}",
        e[0].0
    );
    assert!(e[0].1.contains("`policy set_role: is_admin();`"), "{}", e[0].1);
}

#[test]
fn a_case_that_writes_staff_does_not_accuse_the_admin_test() {
    // `set_role` ne peut écrire que `'staff'` ou `'client'` : l'épreuve
    // `role = 'admin'` reste prouvée, seule `is_staff()` ne prouve plus rien.
    let e = errors(&format!(
        "{CLOSE}
action x(id id, title text) as begin
  update cases set title = :title where id = :id;
end;
policy x: is_staff();
action set_role(user_id id, up bool) as begin
  update profiles set role = case when :up then 'staff' else 'client' end where user_id = :user_id;
end;
policy set_role: authenticated;"
    ));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].0.starts_with(
            "the policy `is_staff()` of action `x` tests the role in `profiles.role` (`profiles.role in ('staff', 'admin')`)"
        ),
        "{}",
        e[0].0
    );
    assert!(!e[0].0.contains("close_case"), "{}", e[0].0);
    // Sans épreuve qui accepte `'staff'`, l'écriture du rôle ne nuit à
    // aucune : il reste l'erreur de l'écriture elle-même.
    let e = errors(&format!(
        "{CLOSE}
action set_role(user_id id, up bool) as begin
  update profiles set role = case when :up then 'staff' else 'client' end where user_id = :user_id;
end;
policy set_role: authenticated;"
    ));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].0.starts_with("action `set_role` updates rows of `profiles`"),
        "{}",
        e[0].0
    );
}

#[test]
fn the_list_of_an_unproven_role_has_one_entry_per_action() {
    // Trente actions de deux écritures chacune comptent sur un rôle que
    // `promote` laisse prendre sous dérogation : une erreur, trente entrées
    // courtes rangées sous le nom du fichier.
    let mut src = String::from(
        "
action promote(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy promote: authenticated unscoped (profiles);",
    );
    for n in 0..30 {
        src.push_str(&format!(
            "
action edit_{n}(id id, title text) as begin
  update cases set title = :title where id = :id;
  delete from cases where id = :id and title = '';
end;
policy edit_{n}: is_admin();"
        ));
    }
    let e: Vec<_> = errors(&src)
        .into_iter()
        .filter(|e| e.0.contains("not covered"))
        .collect();
    assert_eq!(e.len(), 1, "{e:#?}");
    let (m, f) = &e[0];
    assert!(
        m.starts_with("the writes of 30 action(s) are not covered: their policy counts on the global role `profiles.role = 'admin'`, which is not proven: action `promote` may write that role"),
        "{m}"
    );
    let list = m.split("Not covered: ").nth(1).unwrap();
    assert!(list.starts_with("app.lingot: `edit_0` ("), "{list}");
    assert_eq!(list.matches("app.lingot").count(), 1, "{list}");
    for n in 0..30 {
        assert_eq!(list.matches(&format!("`edit_{n}` (")).count(), 1, "{list}");
    }
    // 3 846 octets avant, pour trente actions d'une écriture.
    assert!(m.len() + f.len() < 1_500, "{} + {}", m.len(), f.len());
}

// --- E0224 : la source nommée ------------------------------------------------

#[test]
fn a_history_names_the_generator_that_made_the_value() {
    let table = "
table grants (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  secret text not null
) with history;
";
    for (draw, named, other) in [
        ("random_code(6)", "`random_code(6)`", "random_token()"),
        ("random_token()", "`random_token()`", "random_code"),
    ] {
        let r = check(&app(&format!(
            "{table}
action grant() as begin
  let s = {draw};
  insert into grants (secret) values (:s);
end;
policy grant: authenticated;"
        )));
        let e = r.errors.iter().find(|e| e.code == "E0224").expect("E0224");
        assert!(
            e.message
                .contains(&format!("writes a value from {named} into `grants.secret`")),
            "{}",
            e.message
        );
        assert!(!e.message.contains(other) && !e.fix.contains(other), "{e:#?}");
        assert!(e.fix.contains(named), "{}", e.fix);
    }
}

// --- `timestamp` comparé à une `date` ------------------------------------------

const NOTES: &str = "
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  at timestamp not null default now(),
  title text not null
);
";

fn view(cond: &str) -> lingot_check::Checked {
    check(&app(&format!(
        "{NOTES}
view v(d date) as
  select n.id, n.title from notes n
  where n.owner = session.user_id and {cond}
  order by n.at limit 100;
policy v: authenticated;"
    )))
}

#[test]
fn a_timestamp_is_bounded_by_a_date_with_ge_and_lt() {
    for cond in [
        "n.at >= :d and n.at < :d + 1",
        ":d <= n.at and :d + 1 > n.at",
        "n.at >= today()",
        "n.at >= date_trunc('month', :d) and n.at < date_trunc('month', date_trunc('month', :d) + 31)",
    ] {
        let r = view(cond);
        assert!(r.errors.is_empty(), "{cond}: {:#?}", r.errors);
    }
    // La borne est une borne d'index, comme avec `+ interval '0 seconds'`.
    let r = view("n.at >= date_trunc('month', :d) and n.at < date_trunc('month', date_trunc('month', :d) + 31)");
    let plan = report::explain_text(&report::explain(&r.program.unwrap(), "v").unwrap());
    assert!(plan.contains("IndexRange notes"), "{plan}");
    assert!(
        plan.contains("at >= date_trunc('month', :d) and at < date_trunc('month'"),
        "{plan}"
    );
}

#[test]
fn the_comparisons_that_read_two_ways_are_refused_with_the_form_to_write() {
    // « Après ce jour », « jusqu'à ce jour », « ce jour » : l'instant de
    // minuit, ou le jour entier ? Refusé, avec les deux formes.
    for cond in [
        "n.at > :d",
        "n.at <= :d",
        "n.at = :d",
        "n.at <> :d",
        "n.at between :d and :d + 1",
        ":d >= n.at",
        ":d < n.at",
    ] {
        let r = view(cond);
        let e = r
            .errors
            .iter()
            .find(|e| e.code == "E0205")
            .unwrap_or_else(|| panic!("{cond}: {:#?}", r.errors));
        assert!(e.message.contains("cannot compare"), "{cond}: {}", e.message);
        assert!(
            e.fix.contains("by `>=` and `<` only")
                && e.fix.contains("`x >= d and x < d + 1`")
                && e.fix.contains("`date(x)`"),
            "{cond}: {}",
            e.fix
        );
    }
}

// --- `download ... or` : colonnes différentes --------------------------------

#[test]
fn a_download_that_joins_views_of_different_columns_is_noted() {
    let views = "
view wide() as select n.id, n.title, n.at from notes n where n.owner = session.user_id order by n.id limit 100;
policy wide: authenticated;
view mine() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id limit 100;
policy mine: authenticated;
view mine_too() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id limit 50;
policy mine_too: authenticated;
";
    let run = |download: &str| {
        let r = check(&app(&format!("{NOTES}{views}{download}")));
        assert!(r.errors.is_empty(), "{:#?}", r.errors);
        report::unneeded_unguarded_notes(&r.program.unwrap())
    };
    let notes = run("download \"/n.csv\" () from wide() or mine() as csv;");
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(
        notes[0].starts_with(
            "download \"/n.csv\" joins views `wide` (id, title, at) and `mine` (id, title) by `or`: their columns differ"
        ),
        "{}",
        notes[0]
    );
    // Mêmes colonnes, même ordre : rien à dire.
    let notes = run("download \"/n.csv\" () from mine() or mine_too() as csv;");
    assert!(notes.is_empty(), "{notes:#?}");
}
