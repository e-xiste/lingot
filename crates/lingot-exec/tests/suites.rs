//! Suites du premier jet de Réservations, à l'exécution : liste de valeurs
//! nues, `or` de vues, jointure par un paramètre, expression d'agrégats
//! d'une sous-requête scalaire, variable de littéraux pour une énumération.
//!
//! Le fuseau est UTC (aucun n'est réglé dans ce processus).

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::bind::{json_object, json_rows};
use lingot_exec::{Caller, ExecError, ViewCall, run_view_first};
use lingot_store::Store;
use lingot_store::value::{parse_date, parse_timestamp};
use std::cell::Cell;

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n";

const SOURCE: &str = "
enum role ('client', 'staff');
enum status ('pending', 'confirmed', 'cancelled');
enum reason ('client', 'staff', 'expired');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, name text not null, role role not null, unique (user_id));
table services (id id primary key, name text not null, duration_min int not null);
table bookings (
  id id primary key,
  client_id id not null references auth_user(id) on delete cascade,
  staff_id id not null references auth_user(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  start timestamp not null,
  duration_min int not null,
  status status not null default 'pending',
  cancel_reason reason
);
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff');
predicate is_client() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');

action join_as(name text, role role) as
begin
  insert into profiles (user_id, name, role) values (session.user_id, :name, :role);
end;
policy join_as: authenticated unscoped (profiles);
action add_service(name text, duration_min int) as
begin
  let id = insert into services (name, duration_min) values (:name, :duration_min) returning id;
  return :id as id;
end;
policy add_service: authenticated;
action book(service_id id, start timestamp, staff id = null, minutes int = null) as
begin
  check :staff is not null and :minutes is not null else 'missing';
  let id = insert into bookings (client_id, staff_id, service_id, start, duration_min)
    values (session.user_id, :staff, :service_id, :start, :minutes) returning id;
  return :id as id;
end;
policy book: authenticated;
action cancel(id id, by_staff bool) as
begin
  let who = case when :by_staff then 'staff' else 'client' end;
  update bookings set status = 'cancelled', cancel_reason = :who where id = :id and client_id = session.user_id;
  let n = select count(*) from bookings b where b.id = :id and b.cancel_reason = :who;
  return :who as who, :n as n;
end;
policy cancel: authenticated;

view slots(service_id id, day date) returns one as
  select s.name,
         array(select :day + interval '9 hours' + g.value * interval '15 minutes'
               from generate_series(0, 2) g order by g.value limit 3) as slots,
         array(select b.id from bookings b where b.service_id = s.id order by b.id limit 10) as ids,
         array(select b.status from bookings b where b.service_id = s.id order by b.id limit 10) as states,
         array(select b.cancel_reason from bookings b where b.service_id = s.id order by b.id limit 10) as reasons,
         array(select b.id as id from bookings b where b.service_id = s.id order by b.id limit 10) as objects
  from services s where s.id = :service_id;
policy slots: public;

view all_bookings(status status = null) as
  check :status is null or :status <> 'cancelled' else 'no_cancelled' status 422
  select b.id, b.status from bookings b
  where (:status is null or b.status = :status)
  order by b.start, b.id page 2 scan (bookings);
policy all_bookings: is_staff();
view my_bookings(status status = null) as
  select b.id, b.status from bookings b
  where b.client_id = session.user_id and (:status is null or b.status = :status)
  order by b.start, b.id page 2;
policy my_bookings: is_client();

view staff_for(service_id id) as
  select p.user_id, p.name, s.name as service_name
  from profiles p join services s on s.id = :service_id
  where p.role = 'staff'
  order by p.user_id limit 10 scan (profiles);
policy staff_for: authenticated;

view planning() as
  select p.user_id,
         (select coalesce((100 * sum(b.duration_min) + 270) / 540, 0) from bookings b
            where b.staff_id = p.user_id and b.status in ('pending', 'confirmed')) as percent,
         (select case when count(*) = 0 then -1 else (2 * sum(b.duration_min) + count(*)) / (2 * count(*)) end
            from bookings b where b.staff_id = p.user_id) as average,
         (select max(b.duration_min) - min(b.duration_min) from bookings b where b.staff_id = p.user_id) as spread
  from profiles p where p.user_id = session.user_id limit 1;
policy planning: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store }
}

fn int(n: i64) -> Value {
    Value::Int(n)
}

fn ts(s: &str) -> Value {
    Value::Ts(parse_timestamp(s).unwrap_or_else(|| panic!("{s}")))
}

fn made(app: &App, action: &str, params: &[Value], user: u64) -> u64 {
    match app.act(action, params, Some(user)).unwrap().as_slice() {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

/// Un compte et son profil. `role` : rang dans l'énumération (0 client, 1 staff).
fn member(app: &App, email: &str, role: u8) -> u64 {
    let user = app.user(email);
    app.act("join_as", &[text(email), Value::Enum(role)], Some(user))
        .unwrap();
    user
}

fn enums(app: &App) -> Vec<Vec<String>> {
    app.p.schema.enum_values()
}

fn object(app: &App, view: &str, row: &[Value]) -> String {
    let v = &app.p.views[app.p.view(view).unwrap()];
    let mut out = String::new();
    json_object(row, &v.out, &enums(app), &mut out);
    out
}

/// Un client, un membre du personnel, une prestation et trois réservations
/// du client (30, 45 et 120 minutes), la troisième annulée.
struct Seed {
    client: u64,
    staff: u64,
    service: u64,
    bookings: [u64; 3],
}

fn seed(app: &App) -> Seed {
    let client = member(app, "ana@x.io", 0);
    let staff = member(app, "lou@x.io", 1);
    let service = made(app, "add_service", &[text("Coupe"), int(30)], staff);
    let book =
        |start: &str, minutes: i64| made(app, "book", &[id(service), ts(start), id(staff), int(minutes)], client);
    let bookings = [
        book("2027-03-02T09:00:00Z", 30),
        book("2027-03-02T10:00:00Z", 45),
        book("2027-03-02T11:00:00Z", 120),
    ];
    let out = app
        .act("cancel", &[id(bookings[2]), Value::Bool(true)], Some(client))
        .unwrap();
    assert_eq!(out, [text("staff"), int(1)]);
    Seed {
        client,
        staff,
        service,
        bookings,
    }
}

// ---- Liste de valeurs nues ----

#[test]
fn a_list_of_values_is_rendered_bare() {
    let app = app("suites-values");
    let d = seed(&app);
    let day = Value::Date(parse_date("2027-03-02").unwrap());
    let rows = app
        .view_at("slots", &[id(d.service), day.clone()], None, None)
        .unwrap()
        .rows;
    // Les lignes restent des lignes : une valeur chacune.
    assert_eq!(
        rows[0][1],
        Value::List(vec![
            vec![ts("2027-03-02T09:00:00Z")],
            vec![ts("2027-03-02T09:15:00Z")],
            vec![ts("2027-03-02T09:30:00Z")],
        ])
    );
    let [a, b, c] = d.bookings;
    assert_eq!(
        object(&app, "slots", &rows[0]),
        format!(
            "{{\"name\":\"Coupe\",\"slots\":[\"2027-03-02T09:00:00Z\",\"2027-03-02T09:15:00Z\",\"2027-03-02T09:30:00Z\"],\"ids\":[{a},{b},{c}],\"states\":[\"pending\",\"pending\",\"cancelled\"],\"reasons\":[null,null,\"staff\"],\"objects\":[{{\"id\":{a}}},{{\"id\":{b}}},{{\"id\":{c}}}]}}"
        )
    );
    // Sans ligne : des listes vides.
    let other = made(&app, "add_service", &[text("Soin"), int(60)], d.staff);
    let rows = app.view_at("slots", &[id(other), day], None, None).unwrap().rows;
    assert!(object(&app, "slots", &rows[0]).ends_with("\"ids\":[],\"states\":[],\"reasons\":[],\"objects\":[]}"));
}

// ---- `or` de vues ----

fn first(
    app: &App,
    user: Option<u64>,
    status: Value,
    cursor: Option<&str>,
    spent: &Cell<u64>,
) -> (usize, Result<lingot_exec::ViewResult, ExecError>) {
    let params = [status];
    let calls: Vec<ViewCall> = ["all_bookings", "my_bookings"]
        .iter()
        .map(|name| ViewCall {
            view: &app.p.views[app.p.view(name).unwrap()],
            params: &params,
            cursor,
            limit: None,
        })
        .collect();
    let r = app.store.read().unwrap();
    run_view_first(&app.p.schema, &r, &calls, Caller::User(user), now(), spent)
}

#[test]
fn the_first_view_whose_policy_admits_the_caller_answers() {
    let app = app("suites-or");
    let d = seed(&app);
    let other = member(&app, "zoe@x.io", 0);
    made(
        &app,
        "book",
        &[id(d.service), ts("2027-03-02T09:30:00Z"), id(d.staff), int(15)],
        other,
    );
    let nobody = app.user("nul@x.io");
    let spent = Cell::new(0);
    let ids = |r: &lingot_exec::ViewResult| -> Vec<Value> { r.rows.iter().map(|x| x[0].clone()).collect() };

    // Le personnel : la première vue, toutes les réservations, page par page.
    let (i, res) = first(&app, Some(d.staff), Value::Null, None, &spent);
    let page = res.unwrap();
    assert_eq!(i, 0);
    assert_eq!(page.rows.len(), 2);
    let (i, res) = first(&app, Some(d.staff), Value::Null, page.next_cursor.as_deref(), &spent);
    assert_eq!((i, res.unwrap().rows.len()), (0, 2));
    // Un client : la seconde, les siennes seulement, sans parcours.
    let (i, res) = first(&app, Some(d.client), Value::Null, None, &Cell::new(0));
    let page = res.unwrap();
    assert_eq!(i, 1);
    assert_eq!(ids(&page), [id(d.bookings[0]), id(d.bookings[1])]);
    let (i, res) = first(&app, Some(other), Value::Null, None, &Cell::new(0));
    assert_eq!((i, res.unwrap().rows.len()), (1, 1));
    // Un `check` de la vue retenue est définitif : le personnel ne retombe
    // pas sur la vue suivante.
    let (i, res) = first(&app, Some(d.staff), Value::Enum(2), None, &Cell::new(0));
    assert_eq!((i, res), (0, Err(failed("no_cancelled"))));
    // Le client n'a pas ce `check` : sa vue filtre.
    let (i, res) = first(&app, Some(d.client), Value::Enum(2), None, &Cell::new(0));
    assert_eq!((i, ids(&res.unwrap())), (1, vec![id(d.bookings[2])]));
    // Toutes refusent : le dernier refus.
    let (i, res) = first(&app, Some(nobody), Value::Null, None, &Cell::new(0));
    assert_eq!((i, res), (1, Err(ExecError::Forbidden)));
    let (i, res) = first(&app, None, Value::Null, None, &Cell::new(0));
    assert_eq!((i, res), (1, Err(ExecError::Unauthenticated)));
    // Les lectures des règles et de la vue retenue sont comptées ensemble.
    let spent = Cell::new(0);
    let (_, res) = first(&app, Some(d.client), Value::Null, None, &spent);
    let read = res.unwrap().rows_read;
    assert!(spent.get() > read && read > 0, "{} {read}", spent.get());
}

// ---- Jointure par un paramètre ----

#[test]
fn a_joined_table_is_read_by_the_parameter() {
    let app = app("suites-join");
    let d = seed(&app);
    let second = member(&app, "sam@x.io", 1);
    let rows = app.view("staff_for", &[id(d.service)], d.client).unwrap();
    assert_eq!(
        rows,
        [
            vec![id(d.staff), text("lou@x.io"), text("Coupe")],
            vec![id(second), text("sam@x.io"), text("Coupe")],
        ]
    );
    // Prestation inconnue : la jointure ne trouve rien, aucune ligne.
    assert_eq!(
        app.view("staff_for", &[id(999)], d.client).unwrap(),
        Vec::<Vec<Value>>::new()
    );
}

// ---- Expression d'agrégats dans une sous-requête scalaire ----

#[test]
fn a_scalar_subquery_computes_over_its_aggregates() {
    let app = app("suites-scalar");
    let d = seed(&app);
    // Le personnel : 30 + 45 minutes en cours (la troisième est annulée),
    // arrondi de 100 × 75 / 540 = 14 ; moyenne arrondie de 195 / 3 = 65.
    assert_eq!(
        app.view("planning", &[], d.staff).unwrap(),
        [vec![id(d.staff), int(14), int(65), int(90)]]
    );
    // 195 minutes donnent 36.
    made(
        &app,
        "book",
        &[id(d.service), ts("2027-03-03T09:00:00Z"), id(d.staff), int(120)],
        d.client,
    );
    assert_eq!(app.view("planning", &[], d.staff).unwrap()[0][1], int(36));
    // Sans ligne : `coalesce` rend 0, `case` sa branche, `max - min` nul.
    assert_eq!(
        app.view("planning", &[], d.client).unwrap(),
        [vec![id(d.client), int(0), int(-1), Value::Null]]
    );
}

// ---- Petits correctifs ----

#[test]
fn a_let_of_literals_is_written_as_an_enumeration() {
    let app = app("suites-let");
    let d = seed(&app);
    // `seed` a annulé la troisième par `:who` = 'staff' : la colonne porte
    // la valeur de l'énumération (rang 1), et la comparaison la retrouve.
    let rows = app
        .view_at("slots", &[id(d.service), Value::Date(today())], None, None)
        .unwrap()
        .rows;
    assert_eq!(
        rows[0][4],
        Value::List(vec![vec![Value::Null], vec![Value::Null], vec![Value::Enum(1)]])
    );
    let out = app
        .act("cancel", &[id(d.bookings[0]), Value::Bool(false)], Some(d.client))
        .unwrap();
    assert_eq!(out, [text("client"), int(1)]);
    // Le `check ... is not null` arrête l'action avant l'écriture.
    assert_eq!(
        app.act(
            "book",
            &[id(d.service), ts("2027-03-05T09:00:00Z"), Value::Null, int(30)],
            Some(d.client)
        ),
        Err(failed("missing"))
    );
    let _ = json_rows;
}
