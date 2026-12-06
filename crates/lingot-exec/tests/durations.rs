//! Seconde tranche du calcul, à l'exécution : division et modulo entiers,
//! durées, `extract`, `date(...)`, passage d'une date à un instant, bornes
//! d'index calculées sur un `timestamp`.
//!
//! Tous les tests de ce fichier tournent dans le fuseau de Paris (le fuseau
//! est global au processus, et ce fichier est un processus à lui seul). La
//! règle POSIX est donnée en clair : aucun fichier du système n'est lu.
//! En 2026, l'heure d'été va du 29 mars 01:00 UTC au 25 octobre 01:00 UTC.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::ExecError;
use lingot_store::Store;
use lingot_store::tz::{self, Tz};
use lingot_store::value::{parse_date, parse_timestamp};

const TOML: &str = "name = \"slots\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/slots.redb\"\n";

const SOURCE: &str = "
table slots (
  id id primary key,
  staff id not null references auth_user(id) on delete cascade,
  start timestamp not null,
  minutes int not null,
  price int not null,
  day date,
  ended timestamp,
  status text not null,
  created_at timestamp not null
);
action put(start timestamp, minutes int = 30, price int = 0, day date = null, ended timestamp = null,
           status text = 'pending', created_at timestamp = null) as
begin
  let id = insert into slots (staff, start, minutes, price, day, ended, status, created_at)
           values (session.user_id, :start, :minutes, :price, :day, :ended, :status, coalesce(:created_at, now()))
           returning id;
  return :id as id;
end;
policy put: authenticated;
action book(start timestamp, minutes int) as
begin
  check extract(minute from :start) % 15 = 0 and extract(second from :start) = 0 else 'not_a_quarter';
  check extract(hour from :start) >= 9 and extract(hour from :start) < 18 else 'closed';
  let id = insert into slots (staff, start, minutes, price, day, status, created_at)
           values (session.user_id, :start, :minutes, 0, date(:start), 'pending', now()) returning id;
  return :id as id, :start + :minutes * interval '1 minute' as fin, date(:start) as day,
         extract(epoch from :minutes * interval '1 minute') as seconds;
end;
policy book: authenticated;
action discount(id id, percent int, per int) as
begin
  insert into slots (staff, start, minutes, price, status, created_at) values (session.user_id, now(), 1, 1, 'marker', now());
  update slots set price = (price * (100 - :percent) + :per / 2) / :per where id = :id and staff = session.user_id;
  return 100 % :per as rest;
end;
policy discount: authenticated;
action extend(id id, n int) as
begin
  insert into slots (staff, start, minutes, price, status, created_at) values (session.user_id, now(), 1, 1, 'marker', now());
  update slots set ended = start + :n * interval '1 day' where id = :id and staff = session.user_id;
end;
policy extend: authenticated;
view calc(id id, a int, b int = null) returns one as
  select :a / :b as q, :a % :b as r, :a + :b / 2 as mixed, :a / :b * :b + :a % :b as back,
         (s.price * :a + 50) / 100 as rounded
  from slots s where s.id = :id and s.staff = session.user_id;
policy calc: authenticated;
view modulo(id id, a int, b int) returns one as
  select :a % :b as r from slots s where s.id = :id and s.staff = session.user_id;
policy modulo: authenticated;
view parts(id id) returns one as
  select extract(year from s.start) as y, extract(month from s.start) as mo, extract(day from s.start) as d,
         extract(hour from s.start) as h, extract(minute from s.start) as mi, extract(second from s.start) as sec,
         extract(dow from s.start) as dow, extract(epoch from s.start) as epoch, date(s.start) as local_day,
         extract(year from s.day) as dy, extract(month from s.day) as dmo, extract(day from s.day) as dd,
         extract(dow from s.day) as ddow
  from slots s where s.id = :id and s.staff = session.user_id;
policy parts: authenticated;
view times(id id) returns one as
  select s.start + s.minutes * interval '1 minute' as fin, interval '1 hour' + s.start as plus_hour,
         s.start - interval '1 day' as eve, s.day + interval '0 seconds' as day_start,
         s.day + interval '1 day' as day_later, s.day + 1 + interval '0 seconds' as next_day_start,
         s.day - interval '90 minutes' as before, extract(epoch from s.ended - s.start) as seconds,
         extract(epoch from s.start - s.ended) as negative, s.ended - s.start >= interval '2 hours' as long,
         extract(epoch from interval '90 minutes' - 2 * interval '1 hour') as const_seconds
  from slots s where s.id = :id and s.staff = session.user_id;
policy times: authenticated;
view of_day(day date) as
  select s.id from slots s
  where s.staff = session.user_id and s.start >= :day + interval '0 seconds' and s.start < :day + interval '1 day'
  order by s.start, s.id limit 100;
policy of_day: authenticated;
view of_day_exact(day date) as
  select s.id from slots s
  where s.staff = session.user_id and s.start >= :day + interval '0 seconds' and s.start < :day + 1 + interval '0 seconds'
  order by s.start, s.id limit 100;
policy of_day_exact: authenticated;
view stale() as
  select s.id from slots s
  where s.staff = session.user_id and s.status = 'pending' and s.created_at <= now() - interval '2 hours'
  order by s.created_at, s.id limit 100;
policy stale: authenticated;
view soon() as
  select s.id from slots s
  where s.staff = session.user_id and s.start >= now() and s.start < now() + interval '24 hours'
  order by s.start, s.id limit 100;
policy soon: authenticated;
view busy_after(at timestamp) as
  select s.id from slots s
  where s.staff = session.user_id and s.start + s.minutes * interval '1 minute' > :at
  order by s.id limit 100;
policy busy_after: authenticated;
view at_hour(hour int) as
  select s.id from slots s where s.staff = session.user_id and extract(hour from s.start) = :hour order by s.id limit 100;
policy at_hour: authenticated;
view before(n int) as
  select s.id from slots s where s.staff = session.user_id and s.start < now() + :n * interval '1 day'
  order by s.start, s.id limit 100;
policy before: authenticated;
view waits() returns one as
  select extract(epoch from max(now() - s.created_at)) as longest,
         coalesce(sum(extract(epoch from now() - s.created_at)), 0) / 60 as minutes
  from slots s where s.staff = session.user_id;
policy waits: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    tz::set(Tz::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap());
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

fn micros(s: &str) -> i64 {
    parse_timestamp(s).unwrap_or_else(|| panic!("{s}"))
}

fn ts(s: &str) -> Value {
    Value::Ts(micros(s))
}

fn date(s: &str) -> Value {
    Value::Date(parse_date(s).unwrap_or_else(|| panic!("{s}")))
}

/// Paramètres de `put`, dans l'ordre : seul `start` est obligatoire.
struct Slot {
    start: Value,
    minutes: i64,
    price: i64,
    day: Value,
    ended: Value,
    status: &'static str,
    created_at: Value,
}

fn slot(start: &str) -> Slot {
    Slot {
        start: ts(start),
        minutes: 30,
        price: 0,
        day: Value::Null,
        ended: Value::Null,
        status: "pending",
        created_at: Value::Null,
    }
}

fn put(app: &App, user: u64, s: Slot) -> u64 {
    let params = [
        s.start,
        int(s.minutes),
        int(s.price),
        s.day,
        s.ended,
        text(s.status),
        s.created_at,
    ];
    match app.act("put", &params, Some(user)).unwrap().as_slice() {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

fn ids(app: &App, view: &str, params: &[Value], user: u64) -> (Vec<u64>, u64) {
    let r = app.view_at(view, params, Some(user), None).unwrap();
    let ids = r
        .rows
        .iter()
        .map(|row| match row[0] {
            Value::Id(n) => n,
            _ => panic!("{row:?}"),
        })
        .collect();
    (ids, r.rows_read)
}

#[test]
fn division_truncates_toward_zero_and_modulo_follows_the_dividend() {
    let (app, user) = app("dur-div");
    let mut s = slot("2026-06-15T10:00:00Z");
    s.price = 1999;
    let item = put(&app, user, s);
    let calc = |a: i64, b: Value| app.view("calc", &[id(item), int(a), b], user).map(|mut r| r.remove(0));
    // q, r, a + b / 2, (a / b) * b + a % b, arrondi de prix × a / 100.
    assert_eq!(calc(7, int(2)), Ok(vec![int(3), int(1), int(8), int(7), int(140)]));
    assert_eq!(calc(-7, int(2)).unwrap()[..4], [int(-3), int(-1), int(-6), int(-7)]);
    assert_eq!(calc(7, int(-2)).unwrap()[..4], [int(-3), int(1), int(6), int(7)]);
    assert_eq!(calc(-7, int(-2)).unwrap()[..4], [int(3), int(-1), int(-8), int(-7)]);
    assert_eq!(calc(0, int(5)).unwrap()[..4], [int(0), int(0), int(2), int(0)]);
    assert_eq!(calc(1, int(3)).unwrap()[..4], [int(0), int(1), int(2), int(1)]);
    // Remise : arrondi(1999 × 15 / 100) = arrondi(299,85) = 300.
    assert_eq!(calc(15, int(1)).unwrap()[4], int(300));
    // `null` se propage ; l'arrondi, qui ne lit pas `:b`, reste calculé.
    assert_eq!(
        calc(7, Value::Null),
        Ok(vec![Value::Null, Value::Null, Value::Null, Value::Null, int(140)])
    );
    // Division et modulo par zéro : un échec propre, jamais une panique.
    assert_eq!(calc(7, int(0)), Err(failed("division_by_zero")));
    assert_eq!(calc(0, int(0)), Err(failed("division_by_zero")));
    let modulo = |a: i64, b: i64| app.view("modulo", &[id(item), int(a), int(b)], user);
    assert_eq!(modulo(7, 0), Err(failed("division_by_zero")));
    assert_eq!(modulo(i64::MIN, 0), Err(failed("division_by_zero")));
    // Le seul quotient qui ne tient pas dans un `int`.
    assert_eq!(calc(i64::MIN, int(-1)), Err(failed("overflow")));
    // Son reste, lui, vaut zéro (comme PostgreSQL).
    assert_eq!(modulo(i64::MIN, -1), Ok(vec![vec![int(0)]]));
    assert_eq!(modulo(i64::MIN, 10), Ok(vec![vec![int(-8)]]));
    assert_eq!(modulo(i64::MAX, i64::MIN), Ok(vec![vec![int(i64::MAX)]]));
}

#[test]
fn division_by_zero_in_an_action_writes_nothing() {
    let (app, user) = app("dur-div-action");
    let mut s = slot("2026-06-15T10:00:00Z");
    s.price = 1999;
    let item = put(&app, user, s);
    let refused = |action: &str, params: &[Value], want: ExecError| {
        let before = app.fingerprint();
        assert_eq!(app.act(action, params, Some(user)), Err(want), "{action}");
        assert!(before == app.fingerprint(), "{action} wrote something");
    };
    // L'insertion qui précède la division est défaite avec elle.
    refused("discount", &[id(item), int(15), int(0)], failed("division_by_zero"));
    // Durée ou instant hors bornes.
    refused("extend", &[id(item), int(i64::MAX)], failed("overflow"));
    refused("extend", &[id(item), int(4_000_000)], failed("overflow"));
    refused("extend", &[id(item), int(-4_000_000)], failed("overflow"));
    let a = &app.p.actions[app.p.action("discount").unwrap()];
    assert!(a.error_codes.contains(&"division_by_zero".to_string()));
    assert!(a.error_codes.contains(&"overflow".to_string()));
    let a = &app.p.actions[app.p.action("extend").unwrap()];
    assert!(!a.error_codes.contains(&"division_by_zero".to_string()));
    // Le cas nominal : 1999 × 85 / 100 = 1699,15, arrondi à 1699.
    assert_eq!(
        app.act("discount", &[id(item), int(15), int(100)], Some(user)),
        Ok(vec![int(0)])
    );
    assert_eq!(
        app.view("calc", &[id(item), int(100), int(1)], user).unwrap()[0][4],
        int(1699)
    );
    app.act("extend", &[id(item), int(2)], Some(user)).unwrap();
    assert_eq!(app.view("times", &[id(item)], user).unwrap()[0][7], int(2 * 86_400));
}

#[test]
fn extract_reads_the_application_time_zone() {
    let (app, user) = app("dur-extract");
    let parts = |start: &str, day: Value| {
        let mut s = slot(start);
        s.day = day;
        let item = put(&app, user, s);
        app.view("parts", &[id(item)], user).unwrap().remove(0)
    };
    let epoch = |s: &str| int(micros(s).div_euclid(1_000_000));
    // Dernière seconde de l'heure d'hiver : 01:59:59 à Paris, un dimanche.
    let at = "2026-03-29T00:59:59Z";
    assert_eq!(
        parts(at, date("2028-02-29")),
        vec![
            int(2026),
            int(3),
            int(29),
            int(1),
            int(59),
            int(59),
            int(0),
            epoch(at),
            date("2026-03-29"),
            // La date : un mardi 29 février.
            int(2028),
            int(2),
            int(29),
            int(2),
        ]
    );
    // Une seconde plus tard il est 03:00:00 : l'heure 2 n'existe pas ce jour-là.
    let at = "2026-03-29T01:00:00Z";
    assert_eq!(
        parts(at, Value::Null)[..9],
        [
            int(2026),
            int(3),
            int(29),
            int(3),
            int(0),
            int(0),
            int(0),
            epoch(at),
            date("2026-03-29")
        ]
    );
    // Retour à l'heure d'hiver : 02:30 existe deux fois, l'époque les distingue.
    let (first, second) = ("2026-10-25T00:30:00Z", "2026-10-25T01:30:00Z");
    let (a, b) = (parts(first, Value::Null), parts(second, Value::Null));
    assert_eq!(a[..7], [int(2026), int(10), int(25), int(2), int(30), int(0), int(0)]);
    assert_eq!(a[..7], b[..7]);
    assert_eq!((a[7].clone(), b[7].clone()), (epoch(first), epoch(second)));
    assert_eq!(epoch(second), int(micros(first) / 1_000_000 + 3600));
    // Le jour, le mois et l'année changent avec le fuseau : 23:30:15 UTC le
    // 31 décembre, c'est déjà le vendredi 1er janvier à Paris.
    assert_eq!(
        parts("2026-12-31T23:30:15Z", Value::Null)[..9],
        [
            int(2027),
            int(1),
            int(1),
            int(0),
            int(30),
            int(15),
            int(5),
            epoch("2026-12-31T23:30:15Z"),
            date("2027-01-01")
        ]
    );
    // L'été : UTC+2. Les fractions de seconde tombent.
    assert_eq!(
        parts("2026-06-15T22:20:30.750000Z", Value::Null)[..9],
        [
            int(2026),
            int(6),
            int(16),
            int(0),
            int(20),
            int(30),
            int(2),
            int(micros("2026-06-15T22:20:30Z") / 1_000_000),
            date("2026-06-16")
        ]
    );
    // Avant 1970 : l'époque est négative, arrondie vers le bas comme la seconde.
    let before = parts("1969-12-31T22:59:59.500000Z", Value::Null);
    assert_eq!(
        before[..9],
        [
            int(1969),
            int(12),
            int(31),
            int(23),
            int(59),
            int(59),
            int(3),
            int(-3601),
            date("1969-12-31")
        ]
    );
    // Une date nulle donne des champs nuls.
    assert_eq!(before[9..], [Value::Null, Value::Null, Value::Null, Value::Null]);
    // Chaque jour de la semaine, 0 = dimanche.
    for (day, dow) in [
        ("2026-12-06", 0),
        ("2026-12-07", 1),
        ("2026-12-08", 2),
        ("2026-12-09", 3),
        ("2026-12-10", 4),
        ("2026-12-11", 5),
        ("2026-12-12", 6),
        ("1970-01-01", 4),
        ("0001-01-01", 1),
    ] {
        assert_eq!(parts("2026-06-15T10:00:00Z", date(day))[12], int(dow), "{day}");
    }
}

#[test]
fn durations_move_instants_and_dates_become_instants_at_local_midnight() {
    let (app, user) = app("dur-times");
    let times = |start: &str, minutes: i64, day: Value, ended: Value| {
        let mut s = slot(start);
        (s.minutes, s.day, s.ended) = (minutes, day, ended);
        let item = put(&app, user, s);
        app.view("times", &[id(item)], user).unwrap().remove(0)
    };
    // Le 29 mars 2026 dure 23 heures à Paris.
    let row = times(
        "2026-03-29T08:00:00Z",
        45,
        date("2026-03-29"),
        ts("2026-03-29T08:01:30.500000Z"),
    );
    assert_eq!(
        row,
        vec![
            ts("2026-03-29T08:45:00Z"), // début + 45 minutes
            ts("2026-03-29T09:00:00Z"), // interval + timestamp
            ts("2026-03-28T08:00:00Z"), // 24 heures plus tôt, pas « la veille à la même heure »
            ts("2026-03-28T23:00:00Z"), // minuit à Paris, en hiver
            ts("2026-03-29T22:00:00Z"), // date + 1 jour : horloge murale, minuit le 30 (règle du 6 décembre)
            ts("2026-03-29T22:00:00Z"), // minuit du lendemain, en été
            ts("2026-03-28T21:30:00Z"), // minuit - 90 minutes
            int(90),                    // 90,5 secondes, tronquées
            int(-90),                   // vers zéro dans les deux sens
            Value::Bool(false),
            int(-1800),
        ]
    );
    // Le 25 octobre dure 25 heures.
    let row = times(
        "2026-10-25T00:30:00Z",
        60,
        date("2026-10-25"),
        ts("2026-10-25T02:30:00Z"),
    );
    assert_eq!(
        row[..10],
        [
            ts("2026-10-25T01:30:00Z"), // une heure plus tard, la même heure à l'horloge
            ts("2026-10-25T01:30:00Z"),
            ts("2026-10-24T00:30:00Z"),
            ts("2026-10-24T22:00:00Z"), // minuit, en été
            ts("2026-10-25T23:00:00Z"), // date + 1 jour : horloge murale, minuit le 26 (règle du 6 décembre)
            ts("2026-10-25T23:00:00Z"), // minuit du lendemain, en hiver
            ts("2026-10-24T20:30:00Z"),
            int(7200),
            int(-7200),
            Value::Bool(true), // deux heures pile : `>=`
        ]
    );
    // `null` se propage : ni jour ni fin.
    let row = times("2026-06-15T10:00:00Z", 0, Value::Null, Value::Null);
    assert_eq!(
        row,
        vec![
            ts("2026-06-15T10:00:00Z"),
            ts("2026-06-15T11:00:00Z"),
            ts("2026-06-14T10:00:00Z"),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            int(-1800),
        ]
    );
    // Une durée négative recule.
    let row = times("2026-06-15T10:00:00Z", -30, Value::Null, Value::Null);
    assert_eq!(row[0], ts("2026-06-15T09:30:00Z"));
    // Un instant reste entre l'an 0 et l'an 9999.
    let item = put(&app, user, slot("9999-12-31T23:30:00Z"));
    assert_eq!(app.view("times", &[id(item)], user), Err(failed("overflow")));
    let mut s = slot("2026-06-15T10:00:00Z");
    s.day = date("0000-01-01");
    let item = put(&app, user, s);
    assert_eq!(app.view("times", &[id(item)], user), Err(failed("overflow")));
}

#[test]
fn an_action_checks_the_quarter_hour_and_the_opening_hours() {
    let (app, user) = app("dur-book");
    let book = |start: &str| app.act("book", &[ts(start), int(45)], Some(user));
    // 09:00 à Paris en été, c'est 07:00 UTC.
    let Ok(row) = book("2026-07-01T07:00:00Z") else {
        panic!()
    };
    assert_eq!(row[1..], [ts("2026-07-01T07:45:00Z"), date("2026-07-01"), int(2700)]);
    // En hiver, 08:00 UTC. Dernier créneau : 17:45.
    assert!(book("2026-12-07T08:00:00Z").is_ok());
    assert!(book("2026-12-07T16:45:00Z").is_ok());
    assert_eq!(book("2026-12-07T07:45:00Z"), Err(failed("closed")));
    assert_eq!(book("2026-12-07T17:00:00Z"), Err(failed("closed")));
    assert_eq!(book("2026-07-01T06:45:00Z"), Err(failed("closed")));
    assert_eq!(book("2026-12-07T09:10:00Z"), Err(failed("not_a_quarter")));
    assert_eq!(book("2026-12-07T09:15:30Z"), Err(failed("not_a_quarter")));
    for quarter in ["09:00:00", "09:15:00", "09:30:00", "09:45:00"] {
        assert!(book(&format!("2026-12-08T{quarter}Z")).is_ok(), "{quarter}");
    }
}

#[test]
fn computed_instants_bound_the_index() {
    let (app, user) = app("dur-bounds");
    let other = app.user("b@x.io");
    let at = |start: &str| put(&app, user, slot(start));
    // Autour du dimanche 29 mars 2026 (minuit à Paris : 23:00 UTC la veille).
    let eve = at("2026-03-28T22:59:59Z");
    let first = at("2026-03-28T23:00:00Z");
    let noon = at("2026-03-29T10:00:00Z");
    let last = at("2026-03-29T21:59:59Z");
    let monday = at("2026-03-29T22:30:00Z");
    let later = at("2026-03-29T23:00:00Z");
    put(&app, other, slot("2026-03-29T10:00:00Z"));
    // `date + interval '1 day'` suit l'horloge murale (règle du 6 décembre) :
    // c'est minuit le lundi, même ce jour de 23 heures. Trois lignes rendues,
    // trois lues ; la fenêtre ne déborde plus sur le lundi.
    assert_eq!(
        ids(&app, "of_day", &[date("2026-03-29")], user),
        (vec![first, noon, last], 3)
    );
    let _ = monday;
    // De minuit à minuit : le jour civil exact.
    assert_eq!(
        ids(&app, "of_day_exact", &[date("2026-03-29")], user),
        (vec![first, noon, last], 3)
    );
    assert_eq!(ids(&app, "of_day_exact", &[date("2026-03-28")], user), (vec![eve], 1));
    assert_eq!(
        ids(&app, "of_day_exact", &[date("2026-03-30")], user),
        (vec![monday, later], 2)
    );
    assert_eq!(ids(&app, "of_day", &[date("2026-04-02")], user), (vec![], 0));
    // Une borne nulle ne sélectionne rien et ne lit rien.
    assert_eq!(ids(&app, "of_day", &[Value::Null], user), (vec![], 0));
    // Un filtre qui lit la ligne : `extract` voit la vraie colonne, pas l'index.
    assert_eq!(ids(&app, "at_hour", &[int(12)], user), (vec![noon], 6));
    assert_eq!(ids(&app, "at_hour", &[int(0)], user).0, vec![first, monday]);
    // Fin d'un créneau : début + durée, comparé à un instant.
    assert_eq!(
        ids(&app, "busy_after", &[ts("2026-03-29T22:15:00Z")], user),
        (vec![last, monday, later], 6)
    );

    // Fenêtres relatives à `now()` (2026-12-04T12:00:00Z dans ces tests).
    let created = |status: &'static str, at: &str| {
        let mut s = slot("2020-01-01T00:00:00Z");
        (s.status, s.created_at) = (status, ts(at));
        put(&app, user, s)
    };
    let old = created("pending", "2026-12-04T09:59:00Z");
    let edge = created("pending", "2026-12-04T10:00:00Z");
    created("pending", "2026-12-04T10:00:01Z");
    created("confirmed", "2026-12-04T08:00:00Z");
    // Les lignes du 29 mars, créées à `now()`, ne sont ni rendues ni lues.
    assert_eq!(ids(&app, "stale", &[], user), (vec![old, edge], 2));
    let _ = at("2026-12-04T11:59:59Z");
    let now_ = at("2026-12-04T12:00:00Z");
    let almost = at("2026-12-05T11:59:59Z");
    let _ = at("2026-12-05T12:00:00Z");
    assert_eq!(ids(&app, "soon", &[], user), (vec![now_, almost], 2));
    // Durée calculée d'un paramètre, puis débordement dans la borne.
    // Avant le 29 mars 2026 à 12:00 UTC : quatre lignes de 2020, trois de mars.
    assert_eq!(ids(&app, "before", &[int(-250)], user).0.len(), 7);
    assert_eq!(ids(&app, "before", &[int(-250)], user).1, 7);
    assert_eq!(ids(&app, "before", &[int(-3000)], user), (vec![], 0));
    let before = |n: i64| app.view("before", &[int(n)], user);
    assert_eq!(before(i64::MAX), Err(failed("overflow")));
    assert_eq!(before(4_000_000), Err(failed("overflow")));
    // Agrégats sur des secondes : la plus longue attente, et leur somme en minutes.
    let waits = app.view("waits", &[], other).unwrap().remove(0);
    assert_eq!(waits, vec![int(0), int(0)]);
    let stranger = app.user("c@x.io");
    assert_eq!(app.view("waits", &[], stranger), Ok(vec![vec![Value::Null, int(0)]]));
    let waits = app.view("waits", &[], user).unwrap().remove(0);
    assert_eq!(waits[0], int(4 * 3600));
    assert_eq!(waits[1], int((2 * 3600 + 60 + 2 * 3600 + 2 * 3600 - 1 + 4 * 3600) / 60));
}
