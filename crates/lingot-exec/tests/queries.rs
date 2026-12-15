//! Requêtes, à l'exécution : suites `generate_series`, parcours déclaré
//! `scan (...)`, recherche `contains`, tri et groupement par expression.
//!
//! Le fuseau est UTC (aucun n'est réglé dans ce processus).

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::ViewResult;
use lingot_store::Store;
use lingot_store::value::{parse_date, parse_timestamp};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n";

const SOURCE: &str = "
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table services (id id primary key, name text not null, price int not null, active bool not null default true);
table bookings (
  id id primary key,
  staff_id id not null references staff(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  client text not null,
  start timestamp not null,
  duration_min int not null,
  price int not null
);
predicate is_staff() as exists (select 1 from staff s where s.user_id = session.user_id);

action add_staff() as
begin
  let id = insert into staff (user_id) values (session.user_id) returning id;
  return :id as id;
end;
policy add_staff: authenticated;
action add_service(name text, price int, active bool = true) as
begin
  let id = insert into services (name, price, active) values (:name, :price, :active) returning id;
  return :id as id;
end;
policy add_service: authenticated;
action add_booking(staff_id id, service_id id, client text, start timestamp, duration_min int, price int) as
begin
  let id = insert into bookings (staff_id, service_id, client, start, duration_min, price)
    values (:staff_id, :service_id, :client, :start, :duration_min, :price) returning id;
  return :id as id;
end;
policy add_booking: authenticated;
action seed(n int) as
begin
  insert into services (name, price) select 'S' || g.value, g.value * 100 from generate_series(1, :n) g;
  let evens = select count(*) from generate_series(1, :n) g where g.value % 2 = 0;
  let total = select coalesce(sum(g.value), 0) from generate_series(1, :n) g;
  return :evens as evens, :total as total;
end;
policy seed: authenticated;

view nums(a int, b int, step int = 1) as
  select g.value as v from generate_series(:a, :b, :step) g order by g.value limit 1000;
policy nums: public;
view last_nums(n int) as
  select g.value as v from generate_series(1, :n) g order by g.value desc limit 3;
policy last_nums: public;
view parity(n int) as
  select g.value % 2 as odd, count(*) as n, coalesce(sum(g.value), 0) as total
  from generate_series(1, :n) g group by g.value % 2 order by total desc limit 10;
policy parity: public;
view sum_to(n int) returns one as
  select count(*) as n, coalesce(sum(g.value), 0) as total from generate_series(1, :n) g;
policy sum_to: public;
view priced() as
  select g.value as hundreds, s.name
  from generate_series(0, 5) g join services s on s.price = g.value * 100
  order by g.value limit 100;
policy priced: public;
view price_grid() as
  select g.value as hundreds, s.name,
         array(select x.name from services x where x.price = g.value * 100 order by x.name, x.id limit 5) as names
  from generate_series(1, 3) g left join services s on s.price = g.value * 100 and s.active = true
  order by g.value limit 100;
policy price_grid: public;

view free_slots(staff_id id, day date, minutes int) as
  select :day + interval '9 hours' + g.value * interval '15 minutes' as start
  from generate_series(0, 35) g
  where :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute' <= :day + interval '18 hours'
    and not exists (select 1 from bookings b
      where b.staff_id = :staff_id
        and b.start < :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute'
        and b.start > :day + interval '9 hours' + g.value * interval '15 minutes' - interval '4 hours'
        and b.start + b.duration_min * interval '1 minute' > :day + interval '9 hours' + g.value * interval '15 minutes')
  order by g.value limit 36;
policy free_slots: public;

view catalogue() as
  select s.id, s.name, s.price from services s where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;
view all_bookings(q text = null) as
  select b.id, b.client, s.name as service
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q)) or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 3 scan (bookings);
policy all_bookings: is_staff();
view by_key() as
  select b.id from bookings b order by b.id page 2 scan (bookings);
policy by_key: is_staff();
view service_count() returns one as
  select count(*) as n, count(*) filter (where s.active = true) as active from services s scan (services);
policy service_count: public;

view revenue(staff_id id) as
  select date(b.start) as day, sum(b.price) as total, count(*) as n
  from bookings b where b.staff_id = :staff_id
  group by date(b.start) order by total desc, day limit 100;
policy revenue: is_staff();
view by_amount(staff_id id) as
  select b.client, b.price * b.duration_min as amount
  from bookings b where b.staff_id = :staff_id
  order by b.price * b.duration_min desc, lower(b.client) limit 50;
policy by_amount: is_staff();
view top_amounts(staff_id id) as
  select b.client, b.price * b.duration_min as amount
  from bookings b where b.staff_id = :staff_id
  order by amount desc, b.id limit 2;
policy top_amounts: is_staff();

view probe(id id, pat text = null) returns one as
  select contains(b.client, :pat) as hit, contains(lower(b.client), lower(:pat)) as loose,
         lower(b.client) as lowered
  from bookings b where b.id = :id;
policy probe: public;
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

fn service(app: &App, user: u64, name: &str, price: i64, active: bool) -> u64 {
    made(app, "add_service", &[text(name), int(price), Value::Bool(active)], user)
}

#[allow(clippy::too_many_arguments)]
fn booking(app: &App, user: u64, staff: u64, service: u64, client: &str, start: &str, minutes: i64, price: i64) -> u64 {
    let params = [
        id(staff),
        id(service),
        text(client),
        ts(start),
        int(minutes),
        int(price),
    ];
    made(app, "add_booking", &params, user)
}

/// Les valeurs d'une vue à une colonne `int`.
fn ints(rows: Vec<Vec<Value>>) -> Vec<i64> {
    rows.into_iter()
        .map(|r| match r.as_slice() {
            [Value::Int(n)] => *n,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn nums(app: &App, a: i64, b: i64, step: i64) -> Result<Vec<i64>, lingot_exec::ExecError> {
    app.view_at("nums", &[int(a), int(b), int(step)], None, None)
        .map(|r| ints(r.rows))
}

// ---- Suites ----

#[test]
fn a_series_counts_from_first_to_last_included() {
    let (app, _) = app("series");
    assert_eq!(nums(&app, 0, 5, 1).unwrap(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(nums(&app, 3, 3, 1).unwrap(), [3]);
    assert_eq!(nums(&app, -2, 2, 1).unwrap(), [-2, -1, 0, 1, 2]);
    // Le pas : la dernière valeur ne dépasse jamais la borne.
    assert_eq!(nums(&app, 1, 10, 3).unwrap(), [1, 4, 7, 10]);
    assert_eq!(nums(&app, 1, 9, 3).unwrap(), [1, 4, 7]);
    assert_eq!(nums(&app, 0, 5, 100).unwrap(), [0]);
    // Borne basse au-dessus de la haute : aucune ligne, sans erreur.
    assert_eq!(nums(&app, 5, 1, 1).unwrap(), [0i64; 0]);
    assert_eq!(nums(&app, 1, 0, 1).unwrap(), [0i64; 0]);
    // Une suite ne lit aucune ligne.
    let r = app.view_at("nums", &[int(1), int(10), int(1)], None, None).unwrap();
    assert_eq!((r.rows.len(), r.rows_read, r.next_cursor), (10, 0, None));
}

#[test]
fn a_series_stops_at_a_thousand_values() {
    let (app, _) = app("series-limit");
    let all = nums(&app, 1, 1000, 1).unwrap();
    assert_eq!((all.len(), all[0], all[999]), (1000, 1, 1000));
    assert_eq!(nums(&app, 1, 1001, 1), Err(failed("overflow")));
    // Le pas compte : 1 000 valeurs passent, une de plus non.
    assert_eq!(nums(&app, 0, 1998, 2).unwrap().len(), 1000);
    assert_eq!(nums(&app, 0, 2000, 2), Err(failed("overflow")));
    // Un pas nul ou négatif, même pour une suite vide.
    assert_eq!(nums(&app, 0, 5, 0), Err(failed("overflow")));
    assert_eq!(nums(&app, 0, 5, -1), Err(failed("overflow")));
    assert_eq!(nums(&app, 5, 0, -1), Err(failed("overflow")));
    assert_eq!(nums(&app, 5, 0, 0), Err(failed("overflow")));
    // Aux bornes des entiers : ni panique ni enroulement.
    assert_eq!(nums(&app, i64::MIN, i64::MAX, 1), Err(failed("overflow")));
    assert_eq!(
        nums(&app, i64::MIN, i64::MAX, i64::MAX).unwrap(),
        [i64::MIN, -1, i64::MAX - 1]
    );
    assert_eq!(nums(&app, i64::MAX - 1, i64::MAX, 1).unwrap(), [i64::MAX - 1, i64::MAX]);
    assert_eq!(nums(&app, i64::MAX - 1, i64::MAX, i64::MAX).unwrap(), [i64::MAX - 1]);
    assert_eq!(nums(&app, i64::MIN, i64::MIN + 1, 1).unwrap(), [i64::MIN, i64::MIN + 1]);
    // La limite de la vue s'applique après le tri : trois dernières valeurs.
    assert_eq!(
        ints(app.view_at("last_nums", &[int(7)], None, None).unwrap().rows),
        [7, 6, 5]
    );
    assert_eq!(
        app.view_at("last_nums", &[int(1001)], None, None),
        Err(failed("overflow"))
    );
}

#[test]
fn a_series_groups_aggregates_and_joins() {
    let (app, user) = app("series-join");
    let rows = app.view_at("parity", &[int(5)], None, None).unwrap().rows;
    assert_eq!(rows, [[int(1), int(3), int(9)], [int(0), int(2), int(6)]]);
    assert_eq!(
        app.view_at("sum_to", &[int(100)], None, None).unwrap().rows,
        [[int(100), int(5050)]]
    );
    // Suite vide : l'agrégat a quand même sa ligne.
    assert_eq!(
        app.view_at("sum_to", &[int(0)], None, None).unwrap().rows,
        [[int(0), int(0)]]
    );

    service(&app, user, "Coupe", 300, true);
    service(&app, user, "Barbe", 100, true);
    service(&app, user, "Soin", 300, false);
    service(&app, user, "Luxe", 900, true);
    // Une ligne par service dont le prix est dans la suite, dans son ordre.
    let r = app.view_at("priced", &[], None, None).unwrap();
    let got: Vec<(i64, String)> = r
        .rows
        .iter()
        .map(|r| match r.as_slice() {
            [Value::Int(n), Value::Text(t)] => (*n, t.to_string()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], (1, "Barbe".to_string()));
    assert!(got[1].0 == 3 && got[2].0 == 3);
    // Seules les lignes de l'index sont lues : pas un parcours par valeur.
    assert_eq!(r.rows_read, 3);
    // Jointure à gauche : chaque valeur a sa ligne ; `array` corrélé à la valeur.
    let rows = app.view_at("price_grid", &[], None, None).unwrap().rows;
    let names = |v: &Value| match v {
        Value::List(rows) => rows.iter().map(|r| format!("{:?}", r[0])).collect::<Vec<_>>().join(","),
        other => panic!("{other:?}"),
    };
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (&rows[0][0], &rows[0][1], names(&rows[0][2]).contains("Barbe")),
        (&int(1), &text("Barbe"), true)
    );
    assert_eq!(
        (&rows[1][0], &rows[1][1], names(&rows[1][2])),
        (&int(2), &Value::Null, String::new())
    );
    assert_eq!((&rows[2][0], &rows[2][1]), (&int(3), &text("Coupe")));
    assert!(names(&rows[2][2]).contains("Coupe") && names(&rows[2][2]).contains("Soin"));
}

#[test]
fn a_series_feeds_an_insert_and_a_let() {
    let (app, user) = app("series-action");
    assert_eq!(app.act("seed", &[int(4)], Some(user)).unwrap(), [int(2), int(10)]);
    let rows = app.view_at("catalogue", &[], None, None).unwrap().rows;
    let got: Vec<(&Value, &Value)> = rows.iter().map(|r| (&r[1], &r[2])).collect();
    assert_eq!(
        got,
        [
            (&text("S1"), &int(100)),
            (&text("S2"), &int(200)),
            (&text("S3"), &int(300)),
            (&text("S4"), &int(400))
        ]
    );
    // Une suite vide n'écrit rien ; trop longue, elle annule l'action entière.
    assert_eq!(app.act("seed", &[int(0)], Some(user)).unwrap(), [int(0), int(0)]);
    let before = app.fingerprint();
    assert_eq!(app.act("seed", &[int(1001)], Some(user)), Err(failed("overflow")));
    assert_eq!(app.fingerprint(), before);
}

/// Les créneaux libres d'un jour, en « HH:MM ».
fn slots(app: &App, staff: u64, day: &str, minutes: i64) -> Vec<String> {
    let r = app
        .view_at("free_slots", &[id(staff), date(day), int(minutes)], None, None)
        .unwrap();
    let midnight = parse_timestamp(&format!("{day}T00:00:00Z")).unwrap();
    r.rows
        .iter()
        .map(|r| match r.as_slice() {
            [Value::Ts(t)] => {
                let m = (t - midnight) / 60_000_000;
                format!("{:02}:{:02}", m / 60, m % 60)
            }
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn free_slots_skip_what_overlaps_a_booking_and_keep_what_touches_one() {
    let (app, user) = app("slots");
    let me = made(&app, "add_staff", &[], user);
    let other_user = app.user("b@x.io");
    let other = made(&app, "add_staff", &[], other_user);
    let s = service(&app, user, "Coupe", 3000, true);
    // Journée vide : 36 quarts d'heure de 09:00 à 17:45, moins ceux qui
    // finiraient après 18:00.
    let all = slots(&app, me, "2026-12-07", 15);
    assert_eq!((all.len(), all[0].as_str(), all[35].as_str()), (36, "09:00", "17:45"));
    let half = slots(&app, me, "2026-12-07", 30);
    assert_eq!((half.len(), half[34].as_str()), (35, "17:30"));
    assert_eq!(slots(&app, me, "2026-12-07", 60).last().unwrap(), "17:00");
    assert_eq!(slots(&app, me, "2026-12-07", 540), ["09:00"]);
    assert_eq!(slots(&app, me, "2026-12-07", 541), [""; 0]);

    // 10:00–10:30 et 11:00–11:45 pour moi ; la veille, le lendemain et un
    // collègue ne comptent pas.
    booking(&app, user, me, s, "Ana", "2026-12-07T10:00:00Z", 30, 3000);
    booking(&app, user, me, s, "Bob", "2026-12-07T11:00:00Z", 45, 3000);
    booking(&app, user, me, s, "Hier", "2026-12-06T10:00:00Z", 30, 3000);
    booking(&app, user, me, s, "Demain", "2026-12-08T09:00:00Z", 30, 3000);
    booking(&app, user, other, s, "Autre", "2026-12-07T09:00:00Z", 240, 3000);
    let free = slots(&app, me, "2026-12-07", 30);
    // Pris : 09:45 (finirait à 10:15), 10:00, 10:15 ; 10:45 (finirait à
    // 11:15), 11:00, 11:15, 11:30. Libres parce qu'ils se touchent sans se
    // chevaucher : 09:30 (finit à 10:00), 10:30 (commence à la fin, finit à
    // 11:00) et 11:45.
    let taken = ["09:45", "10:00", "10:15", "10:45", "11:00", "11:15", "11:30"];
    let expected: Vec<String> = half.iter().filter(|h| !taken.contains(&h.as_str())).cloned().collect();
    assert_eq!(free, expected);
    for touching in ["09:30", "10:30", "11:45"] {
        assert!(free.contains(&touching.to_string()), "{touching}");
    }
    // Un quart d'heure tient entre deux réservations qui se suivent.
    let quarter = slots(&app, me, "2026-12-07", 15);
    assert_eq!(quarter.len(), 36 - 5);
    assert!(quarter.contains(&"10:30".to_string()) && quarter.contains(&"10:45".to_string()));
    assert!(!quarter.contains(&"11:30".to_string()) && quarter.contains(&"11:45".to_string()));
    // Le collègue a sa propre journée.
    let theirs = slots(&app, other, "2026-12-07", 30);
    assert_eq!((theirs.len(), theirs[0].as_str()), (35 - 16, "13:00"));
    // Une réservation longue commencée avant l'ouverture couvre le matin :
    // la borne basse de l'index (quatre heures) la retrouve.
    booking(&app, user, me, s, "Tôt", "2026-12-07T06:00:00Z", 225, 3000);
    let late = slots(&app, me, "2026-12-07", 15);
    assert_eq!(late[0], "09:45");

    // Les bornes calculées lisent peu : pour chaque créneau, les seules
    // réservations de ce membre dans sa fenêtre, pas toute la table.
    let r = app
        .view_at("free_slots", &[id(other), date("2026-12-07"), int(30)], None, None)
        .unwrap();
    assert!(r.rows_read <= 36, "{}", r.rows_read);
    let r = app
        .view_at("free_slots", &[id(me), date("2026-12-09"), int(30)], None, None)
        .unwrap();
    assert_eq!((r.rows.len(), r.rows_read), (35, 0));
}

// ---- Parcours déclaré ----

#[test]
fn a_catalogue_reads_the_whole_table_through_its_index() {
    let (app, user) = app("catalogue");
    assert_eq!(app.view_at("catalogue", &[], None, None).unwrap().rows.len(), 0);
    for (name, price, active) in [
        ("Soin", 4000, true),
        ("Barbe", 1500, true),
        ("Ancien", 100, false),
        ("Coupe", 3000, true),
        ("Retiré", 100, false),
        ("barbe", 1600, true),
    ] {
        service(&app, user, name, price, active);
    }
    // Anonyme : la vue est publique. Actifs seulement, triés par nom puis
    // identifiant (ordre des octets : les majuscules d'abord).
    let r = app.view_at("catalogue", &[], None, None).unwrap();
    let names: Vec<&Value> = r.rows.iter().map(|r| &r[1]).collect();
    assert_eq!(names, [&text("Barbe"), &text("Coupe"), &text("Soin"), &text("barbe")]);
    // L'index `(active, name, id)` sert le filtre : les inactifs ne sont pas lus.
    assert_eq!(r.rows_read, 4);
    assert_eq!(r.next_cursor, None);
    // Un curseur n'a pas de sens sur une vue `limit`.
    assert_eq!(
        app.view_at("catalogue", &[], None, Some("AAAA")),
        Err(lingot_exec::ExecError::BadCursor)
    );
    // Un agrégat sur toute la table.
    assert_eq!(
        app.view_at("service_count", &[], None, None).unwrap().rows,
        [[int(6), int(4)]]
    );
}

/// Toutes les pages d'une vue paginée : (identifiants par page, lignes lues).
fn pages(app: &App, view: &str, params: &[Value], user: u64) -> (Vec<Vec<u64>>, u64) {
    let mut out = Vec::new();
    let mut read = 0;
    let mut cursor: Option<String> = None;
    loop {
        let r: ViewResult = app.view_at(view, params, Some(user), cursor.as_deref()).unwrap();
        read += r.rows_read;
        out.push(
            r.rows
                .iter()
                .map(|r| match &r[0] {
                    Value::Id(n) => *n,
                    other => panic!("{other:?}"),
                })
                .collect(),
        );
        match r.next_cursor {
            Some(c) => cursor = Some(c),
            None => return (out, read),
        }
        assert!(out.len() < 50, "the cursor does not advance");
    }
}

#[test]
fn a_paged_scan_follows_its_cursor_across_filtered_rows() {
    let (app, user) = app("admin");
    let me = made(&app, "add_staff", &[], user);
    let cut = service(&app, user, "Coupe", 3000, true);
    let care = service(&app, user, "Soin du visage", 4000, true);
    // Dix réservations, de la plus ancienne à la plus récente ; deux à la
    // même heure, départagées par l'identifiant.
    let clients = [
        "Ana", "Bob", "ANABELLE", "Carl", "Dana", "Éric", "Fanny", "Hana", "Ivan", "Banane",
    ];
    let mut ids = Vec::new();
    for (i, c) in clients.iter().enumerate() {
        let hour = if i == 9 { 8 } else { i };
        let start = format!("2026-12-07T{:02}:00:00Z", 9 + hour);
        ids.push(booking(
            &app,
            user,
            me,
            if i == 3 { care } else { cut },
            c,
            &start,
            30,
            3000,
        ));
    }
    // Sans recherche : toutes, par début décroissant puis identifiant.
    let newest_first = [
        ids[8], ids[9], ids[7], ids[6], ids[5], ids[4], ids[3], ids[2], ids[1], ids[0],
    ];
    let (all, read) = pages(&app, "all_bookings", &[Value::Null], user);
    assert_eq!(all.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 3, 1]);
    assert_eq!(all.concat(), newest_first);
    // Chaque page lit la ligne de la règle, ses réservations et leur
    // service, plus une réservation pour savoir s'il en reste : jamais toute
    // la table.
    assert_eq!(read, 4 + 2 * (10 + 3));
    let first = app.view_at("all_bookings", &[Value::Null], Some(user), None).unwrap();
    assert_eq!(first.rows_read, 1 + 2 * (3 + 1));

    // Recherche sans casse, sur le client ou la prestation : les lignes
    // écartées ne décalent pas le curseur.
    let (found, _) = pages(&app, "all_bookings", &[text("ANA")], user);
    let expected = [ids[9], ids[7], ids[4], ids[2], ids[0]];
    assert_eq!(found.concat(), expected);
    assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
    let (found, _) = pages(&app, "all_bookings", &[text("visage")], user);
    assert_eq!(found, [vec![ids[3]]]);
    let (found, _) = pages(&app, "all_bookings", &[text("é")], user);
    assert_eq!(found, [vec![ids[5]]]);
    let (found, _) = pages(&app, "all_bookings", &[text("zzz")], user);
    assert_eq!(found, [Vec::<u64>::new()]);
    // Motif vide : tout passe.
    let (found, _) = pages(&app, "all_bookings", &[text("")], user);
    assert_eq!(found.concat(), newest_first);
    let (found, _) = pages(&app, "all_bookings", &[text("an")], user);
    assert_eq!(found.concat(), [ids[8], ids[9], ids[7], ids[6], ids[4], ids[2], ids[0]]);
    assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 1]);
    // Trois résultats exactement : une page pleine, et pas de page vide
    // après elle. Toute la table était lue pour le savoir ; depuis le
    // 15 décembre 2026, l'index de trigrammes donne les lignes à lire.
    let (found, read) = pages(&app, "all_bookings", &[text("b")], user);
    assert_eq!(found, [vec![ids[9], ids[2], ids[1]]]);
    assert!(read < 1 + 2 * 10, "{read}");

    // Le curseur d'une recherche est une clé de l'index : falsifié, refusé.
    assert_eq!(
        app.view_at("all_bookings", &[Value::Null], Some(user), Some("!!")),
        Err(lingot_exec::ExecError::BadCursor)
    );
    // La règle tient : un compte qui n'est pas du personnel est refusé.
    let stranger = app.user("c@x.io");
    assert_eq!(
        app.view_at("all_bookings", &[Value::Null], Some(stranger), None),
        Err(lingot_exec::ExecError::Forbidden)
    );
    // Dans l'ordre de la clé primaire, sans index.
    let (all, read) = pages(&app, "by_key", &[], user);
    assert_eq!(all.concat(), ids);
    assert_eq!((all.len(), read), (5, 5 + 10 + 4));
}

// ---- Recherche ----

#[test]
fn contains_is_an_exact_substring_test() {
    let (app, user) = app("contains");
    let me = made(&app, "add_staff", &[], user);
    let s = service(&app, user, "Coupe", 3000, true);
    let b = |client: &str| booking(&app, user, me, s, client, "2026-12-07T10:00:00Z", 30, 3000);
    let probe = |row: u64, pat: Value| -> (Value, Value) {
        let r = app.view_at("probe", &[id(row), pat], None, None).unwrap().rows;
        (r[0][0].clone(), r[0][1].clone())
    };
    let (yes, no) = (Value::Bool(true), Value::Bool(false));
    let plain = b("Zoé Martin");
    // (exact, sans casse par `lower` des deux côtés)
    assert_eq!(probe(plain, text("Mart")), (yes.clone(), yes.clone()));
    assert_eq!(probe(plain, text("mart")), (no.clone(), yes.clone()));
    assert_eq!(probe(plain, text("MART")), (no.clone(), yes.clone()));
    assert_eq!(probe(plain, text("Zoé Martin")), (yes.clone(), yes.clone()));
    assert_eq!(probe(plain, text("Zoé Martins")), (no.clone(), no.clone()));
    // Motif vide : vrai. Opérande nul : nul.
    assert_eq!(probe(plain, text("")), (yes.clone(), yes.clone()));
    assert_eq!(probe(plain, Value::Null), (Value::Null, Value::Null));
    // Hors ASCII : octet pour octet ; `lower` suit Unicode.
    assert_eq!(probe(plain, text("é")), (yes.clone(), yes.clone()));
    assert_eq!(probe(plain, text("É")), (no.clone(), yes.clone()));
    assert_eq!(probe(plain, text("e")), (no.clone(), no.clone()));
    let upper = b("ÉLODIE ÇA");
    assert_eq!(probe(upper, text("élodie ça")), (no.clone(), yes.clone()));
    let r = app
        .view_at("probe", &[id(upper), Value::Null], None, None)
        .unwrap()
        .rows;
    assert_eq!(r[0][2], text("élodie ça"));
    // Aucun caractère n'est spécial : `%`, `_`, `*`, `\\`, `.` sont littéraux.
    let odd = b("100% _réel_ a*b c\\d .");
    for pat in ["%", "0%", "_", "_réel_", "*", "a*b", "\\", "c\\d", "."] {
        assert_eq!(probe(odd, text(pat)).0, yes, "{pat}");
    }
    for pat in ["%%", "1_0", "a.b", "a%", "c\\\\d", "100_", ".*"] {
        assert_eq!(probe(odd, text(pat)).0, no, "{pat}");
    }
    for pat in ["%", "_", "*", "\\", ".", "o%", "Zo_", "Z.*"] {
        assert_eq!(probe(plain, text(pat)).0, no, "{pat}");
    }
}

// ---- Tri et groupement par expression ----

#[test]
fn rows_are_sorted_and_grouped_by_computed_values() {
    let (app, user) = app("sort");
    let me = made(&app, "add_staff", &[], user);
    let s = service(&app, user, "Coupe", 3000, true);
    // (client, début, minutes, prix) : montant = prix × minutes.
    for (client, start, minutes, price) in [
        ("dora", "2026-12-07T10:00:00Z", 30, 100), // 3 000
        ("Carl", "2026-12-07T23:30:00Z", 60, 100), // 6 000
        ("bob", "2026-12-08T09:00:00Z", 10, 300),  // 3 000
        ("Ana", "2026-12-08T10:00:00Z", 20, 500),  // 10 000
        ("Eve", "2026-12-09T10:00:00Z", 30, 100),  // 3 000
    ] {
        booking(&app, user, me, s, client, start, minutes, price);
    }
    // Montant décroissant, puis nom sans casse.
    let rows = app.view("by_amount", &[id(me)], user).unwrap();
    let got: Vec<(&Value, &Value)> = rows.iter().map(|r| (&r[0], &r[1])).collect();
    assert_eq!(
        got,
        [
            (&text("Ana"), &int(10_000)),
            (&text("Carl"), &int(6_000)),
            (&text("bob"), &int(3_000)),
            (&text("dora"), &int(3_000)),
            (&text("Eve"), &int(3_000))
        ]
    );
    // Par alias ; la limite garde les premiers du tri, pas les premiers lus.
    let rows = app.view("top_amounts", &[id(me)], user).unwrap();
    assert_eq!(rows, [[text("Ana"), int(10_000)], [text("Carl"), int(6_000)]]);
    // Chiffre d'affaires par jour (UTC), le plus fort d'abord, puis le jour.
    let rows = app.view("revenue", &[id(me)], user).unwrap();
    assert_eq!(
        rows,
        [
            [date("2026-12-08"), int(800), int(2)],
            [date("2026-12-07"), int(200), int(2)],
            [date("2026-12-09"), int(100), int(1)]
        ]
    );
}
