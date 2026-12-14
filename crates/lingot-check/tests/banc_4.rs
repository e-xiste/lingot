//! Banc n° 4 (14 décembre 2026), côté vérification.
//!
//! - le débit déclaré dans une règle (`limit n [failures] per interval '...'
//!   [by account]`), ses refus (E0307), le rapport d'accès, la note d'une
//!   action `public` sans débit ;
//! - le rôle global à côté de chaque épreuve d'un rôle écrit : admis sans
//!   `unscoped` ; sans cela, E0305 dont la correction cite `unscoped (...)` ;
//! - une invitation trouvée par jeton puis recopiée : une seule erreur, qui
//!   montre la forme prouvée (la place est la ligne de membre sans compte) ;
//! - une série agrégée par ligne dans un `array(...)` ;
//! - un curseur par liste paginée ; `unaccent`.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"b4\"\n[data]\npath = \"data/b.redb\"\n";

const SCHEMA: &str = "
enum global_role ('user', 'admin');
enum member_role ('technician', 'manager');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role global_role not null default 'user',
  unique (user_id)
);
table workshops (id id primary key, name text not null, unique (name));
table jobs (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  label text not null,
  created_at timestamp not null default now()
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
action enroll() as begin
  insert into profiles (user_id) values (session.user_id) on conflict do nothing;
end;
policy enroll: authenticated;
view jobs_of(workshop_id id) as
  select j.id, j.label from jobs j where j.workshop_id = :workshop_id order by j.id limit 50;
policy jobs_of: in_workshop(:workshop_id);
action add_job(workshop_id id, label text) as begin
  insert into jobs (workshop_id, label) values (:workshop_id, :label);
end;
policy add_job: in_workshop(:workshop_id);
action rename_job(job_id id, label text) as begin
  update jobs set label = :label where id = :job_id;
end;
policy rename_job: exists (select 1 from jobs j where j.id = :job_id and manages(j.workshop_id));
";

/// La place est la ligne de membre sans compte : la forme prouvée.
const SEATS: &str = "
table members (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  user_id id references auth_user(id) on delete cascade,
  role member_role not null default 'technician',
  invite text,
  invite_until timestamp,
  unique (user_id),
  unique (invite)
);
action invite_technician(workshop_id id) as begin
  let token = random_token();
  insert into members (workshop_id, role, invite, invite_until)
    values (:workshop_id, 'technician', :token, now() + interval '7 days');
  return :token as token;
end;
policy invite_technician: manages(:workshop_id);
action accept_invite(token text) as begin
  let n = update members set user_id = session.user_id, invite = null, invite_until = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_invite' status 404;
end;
policy accept_invite: authenticated;
";

const WITH_ADMIN: &str = "
predicate in_workshop(workshop_id id) as
  exists (select 1 from members m where m.workshop_id = :workshop_id and m.user_id = session.user_id)
  or is_admin();
predicate manages(workshop_id id) as
  exists (select 1 from members m where m.workshop_id = :workshop_id and m.user_id = session.user_id
          and m.role = 'manager')
  or is_admin();
";

/// La même, mais `manages` n'admet pas l'administrateur à côté de l'épreuve.
const WITHOUT_ADMIN: &str = "
predicate in_workshop(workshop_id id) as
  exists (select 1 from members m where m.workshop_id = :workshop_id and m.user_id = session.user_id)
  or is_admin();
predicate manages(workshop_id id) as
  exists (select 1 from members m where m.workshop_id = :workshop_id and m.user_id = session.user_id
          and m.role = 'manager');
";

const INVITE_MANAGER: &str = "
action invite_manager(workshop_id id) as begin
  let token = random_token();
  insert into members (workshop_id, role, invite, invite_until)
    values (:workshop_id, 'manager', :token, now() + interval '7 days');
  return :token as token;
end;
";

fn set(parts: &[&str]) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), parts.concat())],
        ..Default::default()
    }
}

fn ok(parts: &[&str]) -> lingot_check::ir::Program {
    let r = check(&set(parts));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

fn errors(parts: &[&str]) -> Vec<lingot_syntax::Diagnostic> {
    let r = check(&set(parts));
    assert!(!r.errors.is_empty(), "accepted");
    r.errors
}

fn one(parts: &[&str], code: &str) -> (String, String) {
    let errs = errors(parts);
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].code, code, "{errs:#?}");
    assert!(!errs[0].fix.is_empty());
    (errs[0].message.clone(), errs[0].fix.clone())
}

// --- Rôle global à côté de chaque épreuve -----------------------------------

#[test]
fn an_admin_names_a_manager_without_unscoped() {
    let p = ok(&[
        SCHEMA,
        SEATS,
        WITH_ADMIN,
        INVITE_MANAGER,
        "policy invite_manager: is_admin();",
    ]);
    let text = lingot_check::report::access_text(&p);
    assert!(text.contains("global role proven: profiles.role = 'admin'"), "{text}");
    assert!(!text.contains("actions with `unscoped` writes"), "{text}");
}

#[test]
fn a_test_of_the_role_without_the_global_role_beside_it_stays_refused() {
    // `manages` n'admet pas l'administrateur : le rôle qu'il écrit ouvre ce
    // qu'il n'a pas. La correction cite `unscoped (members)` en premier.
    let errs = errors(&[
        SCHEMA,
        SEATS,
        WITHOUT_ADMIN,
        INVITE_MANAGER,
        "policy invite_manager: is_admin();",
    ]);
    let e = errs
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains("`invite_manager`"))
        .unwrap_or_else(|| panic!("{errs:#?}"));
    assert!(
        e.fix
            .contains("say so, `policy invite_manager: is_admin() unscoped (members);`"),
        "{}",
        e.fix
    );
    assert!(
        e.fix.contains("also admits the global role in the same `or`"),
        "{}",
        e.fix
    );
    // Et cette correction compile telle quelle.
    ok(&[
        SCHEMA,
        SEATS,
        WITHOUT_ADMIN,
        INVITE_MANAGER,
        "policy invite_manager: is_admin() unscoped (members);",
    ]);
}

#[test]
fn a_rule_without_the_global_role_does_not_write_a_role_it_lacks() {
    // Un simple membre ne nomme pas un responsable, que `manages` admette
    // l'administrateur ou non.
    for preds in [WITH_ADMIN, WITHOUT_ADMIN] {
        let errs = errors(&[
            SCHEMA,
            SEATS,
            preds,
            INVITE_MANAGER,
            "policy invite_manager: in_workshop(:workshop_id);",
        ]);
        assert!(
            errs.iter()
                .any(|e| e.code == "E0305" && e.message.contains("`invite_manager`")),
            "{errs:#?}"
        );
    }
    // Ni un compte quelconque.
    let errs = errors(&[
        SCHEMA,
        SEATS,
        WITH_ADMIN,
        INVITE_MANAGER,
        "policy invite_manager: authenticated;",
    ]);
    assert!(errs.iter().any(|e| e.code == "E0305"), "{errs:#?}");
}

#[test]
fn the_global_role_itself_is_not_written_beside_its_own_test() {
    // Le rôle global ne se donne pas par ce chemin : `profiles.role` n'est
    // pas « à côté » de lui-même.
    let errs = errors(&[
        SCHEMA,
        SEATS,
        WITH_ADMIN,
        "action promote(user_id id) as begin update profiles set role = 'admin' where user_id = :user_id; end;
policy promote: authenticated;",
    ]);
    assert!(errs.iter().any(|e| e.code == "E0305"), "{errs:#?}");
}

// --- Invitation recopiée ----------------------------------------------------

const COPIED: &str = "
table members (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role member_role not null default 'technician',
  unique (user_id)
);
table invitations (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  role member_role not null default 'technician',
  token text,
  expires_at timestamp,
  unique (token)
);
action invite_technician(workshop_id id) as begin
  let token = random_token();
  insert into invitations (workshop_id, role, token, expires_at)
    values (:workshop_id, 'technician', :token, now() + interval '7 days');
  return :token as token;
end;
policy invite_technician: manages(:workshop_id);
action accept_invite(token text) as begin
  insert into members (workshop_id, user_id, role)
    select i.workshop_id, session.user_id, i.role from invitations i
    where i.token = :token and i.expires_at > now();
  let n = delete from invitations where token = :token and expires_at > now();
  check :n = 1 else 'bad_invite' status 404;
end;
policy accept_invite: authenticated;
action join_team(token text, email text, password text) as begin
  let uid = auth_signup(:email, :password);
  insert into members (workshop_id, user_id, role)
    select i.workshop_id, :uid, i.role from invitations i
    where i.token = :token and i.expires_at > now();
  let n = delete from invitations where token = :token and expires_at > now();
  check :n = 1 else 'bad_invite' status 404;
end;
policy join_team: public;
";

#[test]
fn an_invitation_copied_into_members_is_one_error_that_shows_the_seat() {
    let (msg, fix) = one(&[SCHEMA, COPIED, WITH_ADMIN], "E0305");
    assert!(
        msg.contains("found by the token `token = :token` and copied into `members`"),
        "{msg}"
    );
    // Les autres actions qui recopient sont nommées, les conséquences comptées.
    assert!(msg.contains("copies the same way") && msg.contains("withheld"), "{msg}");
    assert!(
        fix.starts_with("keep the invitation in `members` itself: the seat is the row of `members` without an account"),
        "{fix}"
    );
    assert!(
        fix.contains("let n = update members set user_id = session.user_id, invite = null, invite_until = null where invite = :token and invite_until > now();"),
        "{fix}"
    );
    // La forme que la correction décrit compile.
    ok(&[SCHEMA, SEATS, WITH_ADMIN]);
}

// --- Débit déclaré ----------------------------------------------------------

const OPEN: &str = "
table parcels (id id primary key, code text not null, unique (code));
table visits (id id primary key, parcel_id id not null references parcels(id) on delete cascade, token text not null, unique (token));
action open(code text) as begin
  let pid = select p.id from parcels p where p.code = :code;
  check :pid is not null else 'unknown_code' status 404;
  let token = random_token();
  insert into visits (parcel_id, token) values (:pid, :token);
  return :token as token;
end;
";

fn open(policy: &str) -> String {
    format!("{OPEN}policy open: {policy};")
}

#[test]
fn a_limit_is_listed_by_the_access_report() {
    let p = ok(&[&open("public limit 10 failures per interval '10 minutes'")]);
    let a = p.actions.iter().find(|a| a.name == "open").unwrap();
    assert_eq!(a.status_of("rate_limited"), 429);
    let text = lingot_check::report::access_text(&p);
    assert!(
        text.contains("public limit 10 failures per interval '10 minutes'"),
        "{text}"
    );
    assert!(
        text.contains("limit:  10 refused calls per 10 minutes, counted per client address"),
        "{text}"
    );
    let json = lingot_check::report::access_json(&p);
    assert!(
        json.contains("\"limit\":{\"count\":10,\"counts\":\"failures\",\"seconds\":600,\"by\":\"address\"}"),
        "{json}"
    );
    assert!(lingot_check::report::unlimited_public_notes(&p).is_empty());
    // Par compte, chaque appel.
    let p = ok(&[&open("authenticated limit 30 per interval '1 minute' by account")]);
    let json = lingot_check::report::access_json(&p);
    assert!(
        json.contains("\"limit\":{\"count\":30,\"counts\":\"calls\",\"seconds\":60,\"by\":\"account\"}"),
        "{json}"
    );
}

#[test]
fn a_public_action_that_judges_a_secret_without_limit_gets_a_note_with_the_line() {
    let p = ok(&[&open("public")]);
    let notes = lingot_check::report::unlimited_public_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    let line = "policy open: public limit 10 failures per interval '10 minutes';";
    assert!(notes[0].contains(line), "{}", notes[0]);
    // La ligne proposée compile et fait taire la note.
    let p = ok(&[OPEN, line]);
    assert!(lingot_check::report::unlimited_public_notes(&p).is_empty());
}

#[test]
fn an_invalid_limit_is_refused_with_a_line_that_compiles() {
    for (policy, says) in [
        ("public limit 0 per interval '1 minute'", "limit"),
        ("public limit 10 per interval '2 days'", "interval"),
        ("public limit 10 per interval '1 minute' by account", "by account"),
        ("public limit 10 per interval '1 minute' by address", "by address"),
    ] {
        let errs = errors(&[&open(policy)]);
        // `by address` est le défaut : le mot est refusé dès la lecture.
        let code = if says == "by address" { "E0101" } else { "E0307" };
        let e = errs
            .iter()
            .find(|e| e.code == code)
            .unwrap_or_else(|| panic!("{policy}: {errs:#?}"));
        assert!(e.message.contains(says) || e.fix.contains(says), "{policy}: {e:#?}");
        assert!(!e.fix.is_empty());
    }
}

// --- Série agrégée par ligne ------------------------------------------------

#[test]
fn an_array_aggregates_a_series_per_row() {
    let p = ok(&[
        SCHEMA,
        SEATS,
        WITH_ADMIN,
        "view weeks() as
  select w.name,
         array(select g.value as back, count(j.id) as n
               from generate_series(0, 11) g
               left join jobs j on j.workshop_id = w.id
                 and j.created_at >= today() - 7 * g.value + interval '0 seconds'
                 and j.created_at < today() - 7 * g.value + interval '7 days'
               group by g.value order by g.value limit 12) as weeks
  from workshops w order by w.name, w.id limit 50 scan (workshops);
policy weeks: is_admin();",
    ]);
    let text = lingot_check::report::explain_text(&lingot_check::report::explain(&p, "weeks").unwrap());
    assert!(
        text.contains("Collect array, one sub-plan per row") && text.contains("Aggregate 1 group column(s)"),
        "{text}"
    );
}

#[test]
fn an_array_with_an_aggregate_and_no_group_is_refused_with_both_forms() {
    let errs = errors(&[
        SCHEMA,
        SEATS,
        WITH_ADMIN,
        "view weeks() as
  select w.name, array(select count(*) as n from jobs j where j.workshop_id = w.id order by n limit 1) as weeks
  from workshops w order by w.name, w.id limit 50 scan (workshops);
policy weeks: is_admin();",
    ]);
    let e = errs
        .iter()
        .find(|e| e.code == "E0404")
        .unwrap_or_else(|| panic!("{errs:#?}"));
    assert!(
        e.fix.contains("drop `array`") && e.fix.contains("group by g.value"),
        "{}",
        e.fix
    );
}

// --- Un curseur par liste paginée ; `unaccent` --------------------------------

const LISTS: &str = "
table parcels (id id primary key, code text not null, place text not null, unique (code));
view codes() as select p.code from parcels p order by p.code, p.id page 2 scan (parcels);
policy codes: public;
view places() as select p.place from parcels p order by unaccent(p.place), p.id limit 20 scan (parcels);
policy places: public;
view paged_places() as select p.place from parcels p order by p.place, p.id page 2 scan (parcels);
policy paged_places: public;
";

fn page(decl: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![(
            "app.lingot".into(),
            format!("{LISTS}{decl}\npage \"/login\" () render \"login.html\";"),
        )],
        templates: vec![("login.html".into(), "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>".into()), ("two.html".into(), "<p>{{#each a.rows as c}}{{c.code}}{{/each}}{{#each b.rows as c}}{{c.place}}{{/each}}</p>".into())],
        ..Default::default()
    }
}

#[test]
fn each_paged_list_of_a_page_has_its_own_cursor() {
    let r = check(&page(
        "page \"/two\" (cursor text = null, b_cursor text = null)
  load a = codes(cursor => :cursor) load b = paged_places(cursor => :b_cursor) render \"two.html\";",
    ));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    // Le même paramètre pour les deux : refusé, et la correction nomme le sien.
    let r = check(&page(
        "page \"/two\" (cursor text = null)
  load a = codes(cursor => :cursor) load b = paged_places(cursor => :cursor) render \"two.html\";",
    ));
    let e = r
        .errors
        .iter()
        .find(|e| e.code == "E0212")
        .unwrap_or_else(|| panic!("{:#?}", r.errors));
    assert!(e.message.contains("read the same cursor parameter"), "{}", e.message);
    assert!(
        e.fix.contains("declare `b_cursor text = null`") && e.fix.contains("cursor => :b_cursor"),
        "{}",
        e.fix
    );
    // Un nom quelconque reste refusé.
    let r = check(&page(
        "page \"/two\" (cursor text = null, other text = null)
  load a = codes(cursor => :cursor) load b = paged_places(cursor => :other) render \"two.html\";",
    ));
    assert!(
        r.errors
            .iter()
            .any(|e| e.code == "E0212" && e.fix.contains("`<list>_cursor`")),
        "{:#?}",
        r.errors
    );
}
