//! Forme des réponses, à l'exécution : les colonnes d'un alias pointé
//! restent une ligne plate et se rendent en objet imbriqué ; une suite
//! `generate_series` mène la sous-requête d'un `array(...)`.
//!
//! Le fuseau est UTC (aucun n'est réglé dans ce processus).

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::bind::{json_object, json_rows};
use lingot_store::Store;
use lingot_store::value::{parse_date, parse_timestamp};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n";

const SOURCE: &str = "
table services (id id primary key, name text not null, minutes int not null, active bool not null default true);
table bookings (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  guest_id id references auth_user(id) on delete cascade,
  start timestamp not null
);
action add_service(name text, minutes int, active bool = true) as
begin
  let id = insert into services (name, minutes, active) values (:name, :minutes, :active) returning id;
  return :id as id;
end;
policy add_service: authenticated;
action add_booking(service_id id, start timestamp, guest_id id = null) as
begin
  let id = insert into bookings (owner, service_id, guest_id, start)
    values (session.user_id, :service_id, :guest_id, :start) returning id;
  return :id as id;
end;
policy add_booking: authenticated;

view my_bookings() as
  select b.id, s.id as service.id, g.id as guest.id, s.name as service.name, b.start, g.email as guest.email
  from bookings b join services s on s.id = b.service_id left join auth_user g on g.id = b.guest_id
  where b.owner = session.user_id
  order by b.start, b.id page 2;
policy my_bookings: authenticated;
view by_service() as
  select b.id, s.name as service.name, s.minutes as service.minutes
  from bookings b join services s on s.id = b.service_id
  where b.owner = session.user_id
  order by service.name desc, b.id limit 10;
policy by_service: authenticated;
view booking(id id) returns one as
  select b.id, s.id as service.id, s.name as service.name,
         array(select x.id, g.email as guest.email from bookings x left join auth_user g on g.id = x.guest_id
               where x.service_id = s.id order by x.start, x.id limit 10) as same_service
  from bookings b join services s on s.id = b.service_id
  where b.id = :id and b.owner = session.user_id;
policy booking: authenticated;

view service_slots(service_id id, day date) returns one as
  select s.name,
         array(select :day + interval '9 hours' + g.value * interval '30 minutes' as starts_at
               from generate_series(0, 5) g
               where :day + interval '9 hours' + g.value * interval '30 minutes' + s.minutes * interval '1 minute'
                       <= :day + interval '12 hours'
                 and not exists (select 1 from bookings b
                   where b.service_id = :service_id
                     and b.start = :day + interval '9 hours' + g.value * interval '30 minutes')
               order by g.value limit 6) as slots
  from services s where s.id = :service_id and s.active = true;
policy service_slots: public;
view steps(service_id id, n int, top int) returns one as
  select s.id,
         array(select g.value as v, x.name from generate_series(1, :n) g join services x on x.minutes = g.value * 10
               where g.value * 10 <= s.minutes order by g.value desc limit 100) as down,
         array(select g.value as v from generate_series(1, :n, 2) g order by g.value limit 3) as odd
  from services s where s.id = :service_id and s.minutes <= :top;
policy steps: public;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@x.io");
    (app, user)
}

fn int(n: i64) -> Value {
    Value::Int(n)
}

fn ts(s: &str) -> Value {
    Value::Ts(parse_timestamp(s).unwrap_or_else(|| panic!("{s}")))
}

fn date(s: &str) -> Value {
    Value::Date(parse_date(s).unwrap_or_else(|| panic!("{s}")))
}

fn made(app: &App, action: &str, params: &[Value], user: u64) -> u64 {
    match app.act(action, params, Some(user)).unwrap().as_slice() {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

/// Le JSON d'une ligne de la vue.
fn object(app: &App, view: &str, row: &[Value]) -> String {
    let v = &app.p.views[app.p.view(view).unwrap()];
    let mut out = String::new();
    json_object(row, &v.out, &[], &mut out);
    out
}

fn rows(app: &App, view: &str, rows: &[Vec<Value>]) -> String {
    let v = &app.p.views[app.p.view(view).unwrap()];
    let mut out = String::new();
    json_rows(rows, &v.out, &[], &mut out);
    out
}

#[test]
fn a_dotted_alias_is_a_flat_row_rendered_as_a_nested_object() {
    let (app, user) = app("contract-nested");
    let guest = app.user("guest@x.io");
    let cut = made(&app, "add_service", &[text("Coupe"), int(30), Value::Bool(true)], user);
    let care = made(&app, "add_service", &[text("Soin"), int(60), Value::Bool(true)], user);
    let first = made(
        &app,
        "add_booking",
        &[id(cut), ts("2027-03-02T09:00:00Z"), id(guest)],
        user,
    );
    let second = made(
        &app,
        "add_booking",
        &[id(care), ts("2027-03-02T10:00:00Z"), Value::Null],
        user,
    );
    let third = made(
        &app,
        "add_booking",
        &[id(cut), ts("2027-03-02T11:00:00Z"), Value::Null],
        user,
    );

    // La ligne est plate : une valeur par colonne du `select`.
    let page = app.view_at("my_bookings", &[], Some(user), None).unwrap();
    assert_eq!(page.rows.len(), 2);
    assert_eq!(
        page.rows[0],
        [
            id(first),
            id(cut),
            id(guest),
            text("Coupe"),
            ts("2027-03-02T09:00:00Z"),
            text("guest@x.io")
        ]
    );
    // L'objet prend la place de sa première clé ; ses clés suivent l'ordre du
    // `select`, même séparées.
    assert_eq!(
        object(&app, "my_bookings", &page.rows[0]),
        format!(
            "{{\"id\":{first},\"service\":{{\"id\":{cut},\"name\":\"Coupe\"}},\"guest\":{{\"id\":{guest},\"email\":\"guest@x.io\"}},\"start\":\"2027-03-02T09:00:00Z\"}}"
        )
    );
    // `left join` sans ligne : l'objet reste, ses valeurs sont `null`.
    assert_eq!(
        object(&app, "my_bookings", &page.rows[1]),
        format!(
            "{{\"id\":{second},\"service\":{{\"id\":{care},\"name\":\"Soin\"}},\"guest\":{{\"id\":null,\"email\":null}},\"start\":\"2027-03-02T10:00:00Z\"}}"
        )
    );
    // La pagination suit son cours.
    let next = app
        .view_at("my_bookings", &[], Some(user), page.next_cursor.as_deref())
        .unwrap();
    assert_eq!(
        (next.rows.len(), &next.rows[0][0], next.next_cursor),
        (1, &id(third), None)
    );

    // Tri par l'alias pointé.
    let sorted = app.view_at("by_service", &[], Some(user), None).unwrap().rows;
    assert_eq!(
        rows(&app, "by_service", &sorted),
        format!(
            "[{{\"id\":{second},\"service\":{{\"name\":\"Soin\",\"minutes\":60}}}},{{\"id\":{first},\"service\":{{\"name\":\"Coupe\",\"minutes\":30}}}},{{\"id\":{third},\"service\":{{\"name\":\"Coupe\",\"minutes\":30}}}}]"
        )
    );

    // `returns one`, et un objet dans les lignes d'un `array`.
    let one = app.view_at("booking", &[id(first)], Some(user), None).unwrap().rows;
    assert_eq!(
        object(&app, "booking", &one[0]),
        format!(
            "{{\"id\":{first},\"service\":{{\"id\":{cut},\"name\":\"Coupe\"}},\"same_service\":[{{\"id\":{first},\"guest\":{{\"email\":\"guest@x.io\"}}}},{{\"id\":{third},\"guest\":{{\"email\":null}}}}]}}"
        )
    );
}

#[test]
fn a_series_fills_an_array() {
    let (app, user) = app("contract-slots");
    let cut = made(&app, "add_service", &[text("Coupe"), int(60), Value::Bool(true)], user);
    let old = made(
        &app,
        "add_service",
        &[text("Ancienne"), int(30), Value::Bool(false)],
        user,
    );
    let day = date("2027-03-02");
    let slots = |service: u64| {
        app.view_at("service_slots", &[id(service), day.clone()], None, None)
            .map(|r| object(&app, "service_slots", &r.rows[0]))
    };
    // Six demi-heures dès 9 h ; une heure de prestation finit à midi au plus
    // tard : la durée vient de la ligne externe.
    assert_eq!(
        slots(cut).unwrap(),
        "{\"name\":\"Coupe\",\"slots\":[{\"starts_at\":\"2027-03-02T09:00:00Z\"},{\"starts_at\":\"2027-03-02T09:30:00Z\"},{\"starts_at\":\"2027-03-02T10:00:00Z\"},{\"starts_at\":\"2027-03-02T10:30:00Z\"},{\"starts_at\":\"2027-03-02T11:00:00Z\"}]}"
    );
    // Un créneau pris disparaît (`not exists` lié à `g.value`).
    made(
        &app,
        "add_booking",
        &[id(cut), ts("2027-03-02T09:30:00Z"), Value::Null],
        user,
    );
    made(
        &app,
        "add_booking",
        &[id(cut), ts("2027-03-02T11:00:00Z"), Value::Null],
        user,
    );
    assert_eq!(
        slots(cut).unwrap(),
        "{\"name\":\"Coupe\",\"slots\":[{\"starts_at\":\"2027-03-02T09:00:00Z\"},{\"starts_at\":\"2027-03-02T10:00:00Z\"},{\"starts_at\":\"2027-03-02T10:30:00Z\"}]}"
    );
    // La ligne externe manque (prestation inactive ou inconnue) : `not_found`.
    assert_eq!(slots(old).unwrap_err(), lingot_exec::ExecError::NotFound);
    assert_eq!(slots(999).unwrap_err(), lingot_exec::ExecError::NotFound);
}

#[test]
fn an_array_over_a_series_sorts_joins_and_stays_bounded() {
    let (app, user) = app("contract-steps");
    let mut thirty = 0;
    for (name, minutes) in [("Dix", 10), ("Vingt", 20), ("Trente", 30), ("Quarante", 40)] {
        let made = made(
            &app,
            "add_service",
            &[text(name), int(minutes), Value::Bool(true)],
            user,
        );
        if minutes == 30 {
            thirty = made;
        }
    }
    let steps = |n: i64, top: i64| app.view_at("steps", &[id(thirty), int(n), int(top)], None, None);
    let r = steps(5, 100).unwrap();
    // Jointure par `g.value`, filtre par la ligne externe (30 minutes au
    // plus), tri décroissant en mémoire ; pas de 2 et `limit` pour l'autre.
    assert_eq!(
        object(&app, "steps", &r.rows[0]),
        format!(
            "{{\"id\":{thirty},\"down\":[{{\"v\":3,\"name\":\"Trente\"}},{{\"v\":2,\"name\":\"Vingt\"}},{{\"v\":1,\"name\":\"Dix\"}}],\"odd\":[{{\"v\":1}},{{\"v\":3}},{{\"v\":5}}]}}"
        )
    );
    // `a > b` : un tableau vide.
    let r = steps(0, 100).unwrap();
    assert_eq!(
        object(&app, "steps", &r.rows[0]),
        format!("{{\"id\":{thirty},\"down\":[],\"odd\":[]}}")
    );
    // Plus de 1 000 valeurs : `overflow`, sauf si la ligne externe manque.
    assert_eq!(steps(1000, 100).unwrap().rows.len(), 1);
    assert_eq!(steps(1001, 100).unwrap_err(), failed("overflow"));
    assert_eq!(steps(1001, 5).unwrap_err(), lingot_exec::ExecError::NotFound);
}

// ---- Taille de page choisie par l'appelant, conditions d'entrée ----

const SIZED: &str = "
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table visits (
  id id primary key,
  staff_id id not null references staff(id) on delete cascade,
  day date not null
);
predicate is_staff(staff_id id) as
  exists (select 1 from staff s where s.id = :staff_id and s.user_id = session.user_id);
action join_staff() as
begin
  let id = insert into staff (user_id) values (session.user_id) returning id;
  return :id as id;
end;
policy join_staff: authenticated;
action add_visit(staff_id id, day date) as
begin
  let id = insert into visits (staff_id, day) values (:staff_id, :day) returning id;
  return :id as id;
end;
policy add_visit: is_staff(:staff_id);

view agenda(staff_id id) as
  select v.id, v.day from visits v where v.staff_id = :staff_id order by v.day, v.id page 2 max 4;
policy agenda: is_staff(:staff_id);
view fixed(staff_id id) as
  select v.id from visits v where v.staff_id = :staff_id order by v.day, v.id page 2;
policy fixed: is_staff(:staff_id);

view day_count(staff_id id, day date, n int = null) returns one as
  check :day between today() and today() + 60 else 'day_out_of_range'
  check exists (select 1 from visits v where v.staff_id = :staff_id and v.day = :day) else 'no_visit' status 404
  check :n > 0 else 'bad_n' status 422
  select count(*) as total from visits v where v.staff_id = :staff_id and v.day = :day;
policy day_count: is_staff(:staff_id);
view checked_list(staff_id id, n int) as
  check 10 / :n > 0 else 'too_big'
  select v.id from visits v where v.staff_id = :staff_id order by v.day, v.id page 2 max 4;
policy checked_list: is_staff(:staff_id);
page \"/login\" () render \"login.html\";
";

fn sized_app(name: &str) -> (App, u64, u64) {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SIZED.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@x.io");
    let staff = made(&app, "join_staff", &[], user);
    (app, user, staff)
}

/// Une vue, avec la taille de page demandée.
fn sized(
    app: &App,
    view: &str,
    params: &[Value],
    user: Option<u64>,
    cursor: Option<&str>,
    limit: Option<u64>,
) -> Result<lingot_exec::ViewResult, lingot_exec::ExecError> {
    let v = &app.p.views[app.p.view(view).unwrap()];
    let r = app.store.read().unwrap();
    lingot_exec::run_view_sized(
        &app.p.schema,
        &r,
        v,
        params,
        lingot_exec::Caller::User(user),
        cursor,
        limit,
        now(),
    )
}

#[test]
fn the_caller_chooses_the_page_size_up_to_the_maximum() {
    let (app, user, staff) = sized_app("contract-sized");
    let mut ids = Vec::new();
    for d in 1..=5 {
        ids.push(made(
            &app,
            "add_visit",
            &[id(staff), date(&format!("2026-12-0{d}"))],
            user,
        ));
    }
    let page = |cursor: Option<&str>, limit: Option<u64>| {
        let r = sized(&app, "agenda", &[id(staff)], Some(user), cursor, limit).unwrap();
        let got: Vec<u64> = r
            .rows
            .iter()
            .map(|row| match row[0] {
                Value::Id(n) => n,
                _ => panic!(),
            })
            .collect();
        (got, r.next_cursor)
    };
    // Sans `limit` : la taille déclarée, celle de `run_view`.
    let (rows, next) = page(None, None);
    assert_eq!((rows.as_slice(), next.is_some()), (&ids[..2], true));
    let plain = app.view_at("agenda", &[id(staff)], Some(user), None).unwrap();
    assert_eq!((plain.rows.len(), plain.next_cursor), (2, next));
    // De 1 au maximum.
    let (rows, next1) = page(None, Some(1));
    assert_eq!((rows.as_slice(), next1.is_some()), (&ids[..1], true));
    let (rows, next4) = page(None, Some(4));
    assert_eq!((rows.as_slice(), next4.is_some()), (&ids[..4], true));
    // Le curseur reste valable quand la taille change d'une page à l'autre.
    let (rows, next) = page(next1.as_deref(), Some(3));
    assert_eq!((rows.as_slice(), next.is_some()), (&ids[1..4], true));
    let (rows, next) = page(next.as_deref(), None);
    assert_eq!((rows.as_slice(), next), (&ids[4..], None));
    // Une page exactement pleine en fin de liste n'annonce pas de suite.
    let (rows, next) = page(next4.as_deref(), Some(1));
    assert_eq!((rows.as_slice(), next), (&ids[4..], None));
    // Hors bornes, ou pour une vue sans `max` : refusé.
    for bad in [0, 5, u64::MAX] {
        assert_eq!(
            sized(&app, "agenda", &[id(staff)], Some(user), None, Some(bad)).unwrap_err(),
            failed("invalid_param")
        );
    }
    assert_eq!(
        sized(&app, "fixed", &[id(staff)], Some(user), None, Some(2)).unwrap_err(),
        failed("invalid_param")
    );
    assert_eq!(
        sized(&app, "fixed", &[id(staff)], Some(user), None, None)
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[test]
fn a_view_runs_its_checks_after_its_policy_and_before_its_query() {
    let (app, user, staff) = sized_app("contract-checks");
    let other = app.user("b@x.io");
    // `now()` des tests : 2026-12-04.
    made(&app, "add_visit", &[id(staff), date("2026-12-10")], user);
    let run = |who: Option<u64>, day: &str, n: Value| {
        app.view_at("day_count", &[id(staff), date(day), n], who, None)
            .map(|r| r.rows)
    };
    assert_eq!(run(Some(user), "2026-12-10", int(1)).unwrap(), [[int(1)]]);
    // Chaque condition, dans l'ordre de la source : la première qui échoue
    // donne son code.
    assert_eq!(
        run(Some(user), "2026-12-03", int(0)).unwrap_err(),
        failed("day_out_of_range")
    );
    assert_eq!(
        run(Some(user), "2027-02-03", int(1)).unwrap_err(),
        failed("day_out_of_range")
    );
    assert_eq!(run(Some(user), "2026-12-11", int(0)).unwrap_err(), failed("no_visit"));
    assert_eq!(run(Some(user), "2026-12-10", int(0)).unwrap_err(), failed("bad_n"));
    // Une condition `null` échoue.
    assert_eq!(run(Some(user), "2026-12-10", Value::Null).unwrap_err(), failed("bad_n"));
    // La règle d'abord : un appelant refusé n'apprend rien des conditions.
    assert_eq!(
        run(Some(other), "2026-12-03", int(0)).unwrap_err(),
        lingot_exec::ExecError::Forbidden
    );
    assert_eq!(
        run(None, "2026-12-03", int(0)).unwrap_err(),
        lingot_exec::ExecError::Unauthenticated
    );
    // Les statuts sont ceux de la source.
    let v = &app.p.views[app.p.view("day_count").unwrap()];
    assert_eq!(
        (
            v.status_of("day_out_of_range"),
            v.status_of("no_visit"),
            v.status_of("bad_n")
        ),
        (400, 404, 422)
    );

    // Vue paginée : la condition passe avant le curseur, qui n'est pas lu
    // si elle échoue ; une erreur de calcul dans la condition garde son code.
    let list =
        |n: i64, cursor: Option<&str>| sized(&app, "checked_list", &[id(staff), int(n)], Some(user), cursor, Some(1));
    assert_eq!(list(5, None).unwrap().rows.len(), 1);
    assert_eq!(list(5, Some("!!")).unwrap_err(), lingot_exec::ExecError::BadCursor);
    assert_eq!(list(11, Some("!!")).unwrap_err(), failed("too_big"));
    assert_eq!(list(0, None).unwrap_err(), failed("division_by_zero"));
}
