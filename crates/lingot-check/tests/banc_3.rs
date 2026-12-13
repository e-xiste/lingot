//! Banc n° 3 (12 décembre 2026) : le rôle global prouvé.
//!
//! Une règle, ou une branche d'un `or`, qui exige un rôle global que
//! personne ne peut se donner (`roles::Globals`) couvre les écritures de
//! l'action sans `unscoped`. Chaque essai « refusé » montre qu'une écriture
//! qu'un compte sans le rôle peut atteindre reste une E0305.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"b3\"\n[data]\npath = \"data/b.redb\"\n";

const SCHEMA: &str = "
enum role ('member', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'member',
  unique (user_id)
);
table items (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table parts (
  id id primary key,
  item_id id not null references items(id) on delete cascade,
  label text not null
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate is_staff() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate is_member() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'member');
predicate owns(item_id id) as
  exists (select 1 from items i where i.id = :item_id and i.owner = session.user_id);
predicate can_manage(item_id id) as owns(:item_id) or is_admin();
view parts_of(item_id id) as select p.id, p.label from parts p where p.item_id = :item_id order by p.id limit 50;
policy parts_of: can_manage(:item_id);
action enroll() as begin
  insert into profiles (user_id) values (session.user_id) on conflict do nothing;
end;
policy enroll: authenticated;
";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{SCHEMA}{extra}"))],
        ..Default::default()
    }
}

fn ok(extra: &str) -> lingot_check::ir::Program {
    let r = check(&app(extra));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// L'action nommée est refusée par E0305 ; rend le message et la correction.
fn refused(extra: &str, action: &str) -> (String, String) {
    let r = check(&app(extra));
    let e = r
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains(&format!("`{action}`")))
        .unwrap_or_else(|| panic!("no E0305 for `{action}`: {:#?}", r.errors));
    assert!(!e.fix.is_empty());
    (e.message.clone(), e.fix.clone())
}

const RENAME: &str = "
action rename(item_id id, name text) as begin
  update items set name = :name where id = :item_id;
end;
";

// --- Accepté ----------------------------------------------------------------

#[test]
fn a_branch_that_requires_a_proven_global_role_covers_the_write() {
    let p = ok(&format!("{RENAME}policy rename: can_manage(:item_id);"));
    // `lingot access` nomme le rôle et les actions qu'il couvre.
    let text = lingot_check::report::access_text(&p);
    assert!(
        text.contains("global role proven: profiles.role = 'admin'") && text.contains("these actions name: rename"),
        "{text}"
    );
    assert!(!text.contains("actions with `unscoped` writes"), "{text}");
}

#[test]
fn a_rule_that_is_only_the_role_covers_every_write_of_the_action() {
    ok("
action purge(item_id id, owner id) as begin
  delete from parts where item_id = :item_id;
  delete from items where id = :item_id;
  update items set name = '' where owner = :owner;
end;
policy purge: is_admin();");
    // Un rôle plus large, prouvé lui aussi.
    ok(&format!("{RENAME}policy rename: is_staff();"));
    // `and` : un terme suffit.
    ok(&format!("{RENAME}policy rename: is_admin() and :name <> '';"));
}

#[test]
fn the_role_inside_an_exists_covers_through_each_branch_of_its_or() {
    // `can_manage(p.item_id)` : le lien pour le propriétaire, le rôle pour
    // l'administrateur, à l'intérieur de l'`exists`.
    ok("
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));
action drop_part(part_id id) as begin
  delete from parts where id = :part_id;
end;
policy drop_part: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));");
}

#[test]
fn a_row_put_into_a_guarded_container_is_covered_too() {
    ok("
action add_part(item_id id, label text) as begin
  insert into parts (item_id, label) values (:item_id, :label);
end;
policy add_part: can_manage(:item_id);");
}

#[test]
fn an_administrator_may_give_the_role_and_it_stays_proven() {
    ok(&format!(
        "{RENAME}policy rename: can_manage(:item_id);
action set_role(profile_id id, role role) as begin
  update profiles set role = :role where id = :profile_id;
end;
policy set_role: is_admin() unscoped (profiles);"
    ));
    // (`unscoped (profiles)` : le rôle donné survit à qui l'a donné, règle
    // du 8 décembre 2026, inchangée. La règle de `set_role` exige le rôle :
    // il reste prouvé.)
}

// --- Refusé -----------------------------------------------------------------

#[test]
fn without_the_role_branch_nothing_changed() {
    let (msg, _) = refused(&format!("{RENAME}policy rename: authenticated;"), "rename");
    assert!(msg.contains("does not control"), "{msg}");
}

#[test]
fn a_role_every_account_gets_proves_nothing() {
    // `member` est le défaut de la colonne : chacun l'a.
    refused(
        &format!("{RENAME}policy rename: owns(:item_id) or is_member();"),
        "rename",
    );
    refused(&format!("{RENAME}policy rename: is_member();"), "rename");
}

#[test]
fn a_role_a_user_can_give_to_themselves_proves_nothing() {
    // Une action sans rôle écrit la colonne de rôle sous `unscoped` : son
    // auteur en répond, mais le rôle n'est plus prouvé.
    let free = "
action promote(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy promote: authenticated unscoped (profiles);";
    refused(&format!("{RENAME}policy rename: can_manage(:item_id);{free}"), "rename");
    refused(&format!("{RENAME}policy rename: is_admin();{free}"), "rename");
    // `is_staff` accepte aussi `admin`, que `promote` donne.
    refused(&format!("{RENAME}policy rename: is_staff();{free}"), "rename");
    // Une valeur choisie par l'appelant.
    let chosen = "
action become(role role) as begin
  update profiles set role = :role where user_id = session.user_id;
end;
policy become: authenticated unscoped (profiles);";
    refused(
        &format!("{RENAME}policy rename: can_manage(:item_id);{chosen}"),
        "rename",
    );
    // Bornée hors du rôle exigé : le rôle reste prouvé.
    let bounded = "
action become(role role) as begin
  check :role in ('member') else 'bad_role';
  update profiles set role = :role where user_id = session.user_id;
end;
policy become: authenticated;";
    ok(&format!("{RENAME}policy rename: can_manage(:item_id);{bounded}"));
}

#[test]
fn a_role_given_by_a_lesser_role_proves_nothing() {
    // `staff` nomme des administrateurs : `is_admin` n'est plus prouvé,
    // `is_staff` (qui accepte les deux) le reste.
    let lesser = "
action name_admin(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy name_admin: is_staff() unscoped (profiles);";
    refused(
        &format!("{RENAME}policy rename: can_manage(:item_id);{lesser}"),
        "rename",
    );
}

#[test]
fn moving_the_account_of_a_role_row_proves_nothing() {
    // Prendre la ligne d'un administrateur : la colonne de compte s'écrit
    // sans le rôle.
    let take = "
action take(profile_id id) as begin
  update profiles set user_id = session.user_id where id = :profile_id;
end;
policy take: authenticated unscoped (profiles);";
    refused(&format!("{RENAME}policy rename: can_manage(:item_id);{take}"), "rename");
}

#[test]
fn a_role_tied_to_a_container_is_not_global() {
    // Propriétaire d'une liste quelconque : chacun le devient en créant la
    // sienne.
    let lists = "
table lists (id id primary key, name text not null);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  level role not null default 'member',
  unique (list_id, user_id)
);
action create_list(name text) as begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id, level) values (:l, session.user_id, 'admin');
end;
policy create_list: authenticated;
";
    refused(
        &format!(
            "{lists}{RENAME}policy rename: owns(:item_id) or exists (select 1 from members m where m.user_id = session.user_id and m.level = 'admin');"
        ),
        "rename",
    );
}

#[test]
fn a_branch_without_the_role_must_still_control_the_row() {
    refused(&format!("{RENAME}policy rename: is_admin() or :name <> '';"), "rename");
    refused(
        &format!("{RENAME}policy rename: is_admin() or not is_member();"),
        "rename",
    );
    refused(&format!("{RENAME}policy rename: not is_admin();"), "rename");
    // Dans l'`exists` : la branche sans rôle ne relie la ligne à personne.
    refused(
        "
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and (p.label = 'open' or is_admin()));",
        "relabel",
    );
}

#[test]
fn two_account_columns_in_the_role_table_prove_nothing() {
    let r = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{}{RENAME}policy rename: can_manage(:item_id);",
                SCHEMA.replace(
                    "  role role not null default 'member',",
                    "  role role not null default 'member',\n  named_by id references auth_user(id) on delete set null,"
                )
            ),
        )],
        ..Default::default()
    });
    assert!(
        r.errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.contains("`rename`")),
        "{:#?}",
        r.errors
    );
}

#[test]
fn the_password_of_another_account_still_needs_its_exemption() {
    let reset = "
action reset(user_id id, password text) as begin
  auth_set_password(:user_id, :password);
end;
";
    refused(&format!("{reset}policy reset: is_admin();"), "reset");
    ok(&format!("{reset}policy reset: is_admin() unscoped (auth_user);"));
}

#[test]
fn an_exemption_the_role_made_useless_is_a_note_that_says_what_to_write() {
    // Une application d'avant compile sans changement : une note, pas une
    // erreur.
    let p = ok(&format!(
        "{RENAME}policy rename: can_manage(:item_id) unscoped (items);"
    ));
    let notes = lingot_check::report::unneeded_unguarded_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(
        notes[0].contains("action `rename` declares `unscoped (items)`")
            && notes[0].contains("write `policy rename: can_manage(:item_id);`"),
        "{notes:#?}"
    );
}

#[test]
fn an_exemption_of_precaution_is_still_refused_and_says_what_to_write() {
    // Sans rôle : la dérogation de précaution reste une erreur, et la
    // correction donne la ligne à écrire, celle qui sert conservée.
    let (msg, fix) = refused(
        "
action clear(item_id id) as begin
  delete from parts where item_id = :item_id;
  update items set name = '' where id = :item_id and owner = session.user_id;
end;
policy clear: authenticated unscoped (parts, items);",
        "clear",
    );
    assert!(msg.starts_with("`unscoped` names `items`"), "{msg}");
    assert!(
        fix.starts_with("remove it from `unscoped`: write `policy clear: authenticated unscoped (parts);`"),
        "{fix}"
    );
}

#[test]
fn one_error_per_cause_when_the_role_is_not_proven() {
    // Trois actions comptent sur un rôle que `promote` laisse prendre : une
    // seule E0305, qui nomme la cause et liste les places.
    let r = check(&app(&format!(
        "{RENAME}policy rename: can_manage(:item_id);
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));
action wipe(item_id id) as begin
  delete from items where id = :item_id;
end;
policy wipe: is_admin();
action promote(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy promote: authenticated unscoped (profiles);"
    )));
    let e: Vec<_> = r.errors.iter().filter(|e| e.message.contains("not covered")).collect();
    assert_eq!(e.len(), 1, "{:#?}", r.errors);
    let (m, f) = (&e[0].message, &e[0].fix);
    assert!(
        m.starts_with("the writes of 3 action(s) are not covered: their policy counts on the global role `profiles.role = 'admin'`, which is not proven: action `promote` may write that role"),
        "{m}"
    );
    // Rapport n° 66 : une entrée par action, rangée sous le fichier.
    assert!(m.contains("Not covered: app.lingot: `rename` ("), "{m}");
    for place in ["`rename` (", "`relabel` (", "`wipe` ("] {
        assert!(m.contains(place), "{m}");
    }
    assert!(
        f.starts_with("make the policy of action `promote` require the role"),
        "{f}"
    );
    assert!(m.len() + f.len() < 1100, "{} + {}", m.len(), f.len());
}

// --- random_code, date_trunc, download ... or, corrections --------------------

/// L'erreur de code `code` dont le message contient `needle`.
fn error(extra: &str, code: &str, needle: &str) -> (String, String) {
    let r = check(&app(extra));
    let e = r
        .errors
        .iter()
        .find(|e| e.code == code && e.message.contains(needle))
        .unwrap_or_else(|| panic!("no {code} `{needle}`: {:#?}", r.errors));
    assert!(!e.fix.is_empty());
    (e.message.clone(), e.fix.clone())
}

#[test]
fn random_code_is_a_let_of_an_action_with_a_literal_length() {
    use lingot_check::ir::CStmt;
    let p = ok("
action ask(item_id id) as begin
  let code = random_code(6);
  update items set name = :code where id = :item_id;
end;
policy ask: owns(:item_id);");
    let ask = p.actions.iter().find(|a| a.name == "ask").unwrap();
    assert!(
        matches!(ask.stmts[0], CStmt::LetCode { digits: 6, .. }),
        "{:?}",
        ask.stmts[0]
    );
    for bad in ["random_code()", "random_code(3)", "random_code(13)", "random_code(:n)"] {
        let (_, fix) = error(
            &format!("action ask(n int) as begin let code = {bad}; end; policy ask: authenticated;"),
            "E0204",
            "`random_code` takes one argument",
        );
        assert!(fix.contains("let code = random_code(6);"), "{fix}");
    }
    // Ni dans une vue, ni dans une autre expression.
    error(
        "action ask() as begin let code = 'c' || random_code(6); end; policy ask: authenticated;",
        "E0217",
        "`random_code(n)` is only allowed as the whole value of a `let`",
    );
}

#[test]
fn date_trunc_takes_a_literal_unit_and_a_date() {
    ok("
view month_of(d date) as
  select i.id from items i
  where i.owner = session.user_id and i.id > 0
    and date_trunc('month', :d) <= today() and date_trunc('week', now()) <= today()
  order by i.id limit 10;
policy month_of: authenticated;");
    let (_, fix) = error(
        "view v(d date) returns one as select date_trunc('day', :d) as x from auth_user u where u.id = session.user_id; policy v: authenticated;",
        "E0204",
        "the first argument of `date_trunc`",
    );
    assert!(fix.contains("date_trunc('month', :day)"), "{fix}");
    error(
        "view v(n int) returns one as select date_trunc('month', :n) as x from auth_user u where u.id = session.user_id; policy v: authenticated;",
        "E0205",
        "second argument of `date_trunc`",
    );
}

const EXPORTS: &str = "
view all_items() as select i.id, i.name from items i order by i.id limit 100 scan (items);
policy all_items: is_admin();
view my_items() as select i.id, i.name from items i where i.owner = session.user_id order by i.id limit 100;
policy my_items: authenticated;
";

#[test]
fn a_download_joins_views_by_or() {
    let p = ok(&format!(
        "{EXPORTS}download \"/exports/items.csv\" () from all_items() or my_items() as csv;"
    ));
    // Deux téléchargements, une route : le second est la vue suivante du
    // premier.
    assert_eq!(p.downloads.len(), 2);
    assert!(p.downloads[0].alts == [1] && !p.downloads[0].alt && p.downloads[1].alt);
    let text = lingot_check::report::access_text(&p);
    assert!(
        text.contains("view all_items [is_admin()]") && text.contains("view my_items [authenticated]"),
        "{text}"
    );
    // Chaque vue suivante est jugée comme la première.
    let (_, fix) = error(
        &format!("{EXPORTS}download \"/exports/items.csv\" () from all_items() or nope() as csv;"),
        "E0211",
        "unknown view `nope`",
    );
    assert!(!fix.is_empty());
    // Deux à quatre vues, chacune une fois.
    error(
        &format!("{EXPORTS}download \"/exports/items.csv\" () from all_items() or my_items() or my_items() as csv;"),
        "E0607",
        "view `my_items` is named twice in this `or`",
    );
    let five = (0..5)
        .map(|i| format!("view v{i}() as select i.id, i.name from items i where i.owner = session.user_id order by i.id limit 100;\npolicy v{i}: authenticated;\n"))
        .collect::<String>();
    error(
        &format!("{five}download \"/exports/items.csv\" () from v0() or v1() or v2() or v3() or v4() as csv;"),
        "E0607",
        "more than four views joined by `or` (`v0` ... `v4`)",
    );
    // Un autre `download` du même chemin reste un conflit.
    error(
        &format!(
            "{EXPORTS}download \"/exports/items.csv\" () from all_items() or my_items() as csv;
download \"/exports/items.csv\" () from my_items() as csv;"
        ),
        "E0602",
        "conflicts with",
    );
}

#[test]
fn a_total_per_value_of_a_series_is_told_to_join_and_group() {
    let (msg, fix) = error(
        "
view weeks() as
  select g.value as week,
         (select count(*) from items i where i.owner = session.user_id and length(i.name) >= g.value) as n
  from generate_series(0, 3) g
  order by g.value limit 4;
policy weeks: authenticated;",
        "E0404",
        "is not correlated with the outer row by an equality",
    );
    assert!(msg.contains("a value of `generate_series` (`g.value`)"), "{msg}");
    assert!(
        fix.contains("left join t x on x.owner = session.user_id and") && fix.contains("group by g.value"),
        "{fix}"
    );
    // La forme nommée compile.
    ok("
view weeks() as
  select g.value as week, count(i.id) as n
  from generate_series(0, 3) g
  left join items i on i.owner = session.user_id and length(i.name) >= g.value
  group by g.value
  order by g.value limit 4;
policy weeks: authenticated;");
}

#[test]
fn links_without_a_prefix_says_how_to_show_a_multiline_text() {
    let src = SourceSet {
        toml: Some(format!("{TOML}[auth]\nlogin_page = \"/login\"\n")),
        files: vec![(
            "app.lingot".into(),
            format!("{SCHEMA}
view first_item() returns one as select i.name from items i where i.owner = session.user_id and i.id = 1;
policy first_item: authenticated;
page \"/login\" () load it = first_item() render \"x.html\";"),
        )],
        templates: vec![(
            "x.html".into(),
            "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1><p>{{links it.name}}</p></body></html>".into(),
        )],
        ..Default::default()
    };
    let r = check(&src);
    let e = r
        .errors
        .iter()
        .find(|e| e.code == "E0120")
        .unwrap_or_else(|| panic!("{:#?}", r.errors));
    assert!(e.message.contains("neither `tag=` nor `mention=`"), "{e:?}");
    assert!(
        e.fix.starts_with(
            "to show a text with its line breaks, write `<p class=\"whitespace-pre-line\">{{it.name}}</p>`"
        ),
        "{e:?}"
    );
    // La forme proposée compile.
    let mut fixed = src.clone();
    fixed.templates[0].1 = fixed.templates[0].1.replace(
        "<p>{{links it.name}}</p>",
        "<p class=\"whitespace-pre-line\">{{it.name}}</p>",
    );
    let r = check(&fixed);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
}
