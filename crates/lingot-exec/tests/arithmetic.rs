//! Arithmétique à l'exécution : priorités, dates en jours, propagation de
//! `null`, débordement dans une action (rien n'est écrit) et dans une vue,
//! borne d'index calculée, total d'un produit, mise à jour incrémentale.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::ExecError;
use lingot_store::Store;
use lingot_store::value::{DATE_MAX, DATE_MIN, days_from_civil, parse_date};

const TOML: &str = "name = \"stock\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/stock.redb\"\n";

const SOURCE: &str = "
table stock (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  qty int not null,
  price int not null,
  bonus int,
  bought date
);
action add(qty int, price int, bonus int = null, bought date = null) as
begin
  let id = insert into stock (owner, qty, price, bonus, bought)
           values (session.user_id, :qty, :price, :bonus, :bought) returning id;
  return :id as id;
end;
policy add: authenticated;
action bump(id id, n int) as
begin
  check :n * 2 < 1000 else 'too_big';
  update stock set qty = qty + :n, price = price * 2 where id = :id and owner = session.user_id;
end;
policy bump: authenticated;
action bump_all(n int) as
begin
  insert into stock (owner, qty, price) values (session.user_id, 1, 1);
  update stock set qty = qty + :n where owner = session.user_id;
end;
policy bump_all: authenticated;
action postpone(id id, days int) as
begin
  update stock set bought = bought + :days where id = :id and owner = session.user_id;
  return today() + :days as day;
end;
policy postpone: authenticated;
view calc(id id, a int, b int = null) returns one as
  select s.qty + s.price * :a as mixed, (s.qty + s.price) * :a as grouped, s.qty - s.price - :a as chained,
         -s.qty as neg, s.qty + :b as with_null_param, s.bonus * 2 as with_null_column,
         s.bought + :a as later, :a + s.bought as also_later, s.bought - :a as sooner,
         s.bought - today() as age, today() - s.bought as reverse_age
  from stock s where s.id = :id and s.owner = session.user_id;
policy calc: authenticated;
view recent(days int) as
  select s.id from stock s
  where s.owner = session.user_id and s.bought >= today() - :days
  order by s.bought, s.id limit 100;
policy recent: authenticated;
view window(days int = null) as
  select s.id from stock s
  where s.owner = session.user_id and s.bought > today() - :days and s.bought <= today() + :days
  order by s.bought, s.id page 2;
policy window: authenticated;
view worth() returns one as
  select coalesce(sum(s.qty * s.price), 0) as total, max(s.qty * s.price) as top
  from stock s where s.owner = session.user_id;
policy worth: authenticated;
view rich(floor int) as
  select s.id from stock s where s.owner = session.user_id and s.qty * s.price >= :floor
  order by s.id limit 100;
policy rich: authenticated;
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

fn day(offset: i32) -> Value {
    Value::Date(today() + offset)
}

fn add(app: &App, user: u64, qty: i64, price: i64, bonus: Value, bought: Value) -> u64 {
    match app
        .act("add", &[int(qty), int(price), bonus, bought], Some(user))
        .unwrap()
        .as_slice()
    {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

fn overflow() -> ExecError {
    failed("overflow")
}

#[test]
fn date_bounds_are_the_writable_dates() {
    assert_eq!(i64::from(DATE_MIN), days_from_civil(0, 1, 1));
    assert_eq!(i64::from(DATE_MAX), days_from_civil(9999, 12, 31));
    assert_eq!(parse_date("0000-01-01"), Some(DATE_MIN));
    assert_eq!(parse_date("9999-12-31"), Some(DATE_MAX));
}

#[test]
fn precedence_dates_and_null() {
    let (app, user) = app("arith-calc");
    let item = add(&app, user, 10, 3, Value::Null, day(-5));
    let row = app
        .view("calc", &[id(item), int(4), Value::Null], user)
        .unwrap()
        .remove(0);
    assert_eq!(
        row,
        vec![
            int(22),     // 10 + 3 * 4
            int(52),     // (10 + 3) * 4
            int(3),      // 10 - 3 - 4
            int(-10),    // -qty
            Value::Null, // qty + null
            Value::Null, // null * 2
            day(-1),     // date + 4
            day(-1),     // 4 + date
            day(-9),     // date - 4
            int(-5),     // date - today()
            int(5),      // today() - date
        ]
    );
    // Une date nulle reste nulle, dans les deux sens.
    let undated = add(&app, user, 1, 1, int(7), Value::Null);
    let row = app
        .view("calc", &[id(undated), int(4), int(1)], user)
        .unwrap()
        .remove(0);
    assert_eq!(
        row[4..],
        [
            int(2),
            int(14),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null
        ]
    );
}

#[test]
fn overflow_in_a_view_is_a_clean_failure() {
    let (app, user) = app("arith-view");
    let item = add(&app, user, 10, 3, Value::Null, day(0));
    let calc = |a: i64| app.view("calc", &[id(item), int(a), Value::Null], user);
    // Entier : la multiplication, puis l'addition.
    assert_eq!(calc(i64::MAX), Err(overflow()));
    assert_eq!(calc(i64::MIN), Err(overflow()));
    // Date hors bornes, loin en dessous du débordement d'un entier.
    assert_eq!(calc(4_000_000), Err(overflow()));
    assert_eq!(calc(-4_000_000), Err(overflow()));
    assert!(calc(1000).is_ok());
    // Dans une borne d'index et dans un filtre.
    assert_eq!(app.view("recent", &[int(i64::MIN)], user), Err(overflow()));
    assert_eq!(app.view("recent", &[int(5_000_000)], user), Err(overflow()));
    let big = add(&app, user, i64::MAX, 2, Value::Null, Value::Null);
    assert_eq!(app.view("rich", &[int(0)], user), Err(overflow()));
    assert_eq!(app.view("worth", &[], user), Err(overflow()));
    // Les autres utilisateurs ne sont pas touchés par la ligne fautive.
    let other = app.user("b@x.io");
    assert_eq!(app.view("rich", &[int(0)], other), Ok(vec![]));
    let _ = big;
}

#[test]
fn overflow_in_an_action_writes_nothing() {
    let (app, user) = app("arith-action");
    let item = add(&app, user, 10, 3, Value::Null, day(0));
    let refused = |action: &str, params: &[Value], want: ExecError| {
        let before = app.fingerprint();
        assert_eq!(app.act(action, params, Some(user)), Err(want), "{action}");
        assert!(before == app.fingerprint(), "{action} wrote something");
    };
    // Dans un `check` : le débordement l'emporte sur le code du `check`.
    refused("bump", &[id(item), int(i64::MAX)], overflow());
    refused("bump", &[id(item), int(600)], failed("too_big"));
    // Dans un `set`, après une insertion de la même action : tout est défait.
    refused("bump_all", &[int(i64::MAX)], overflow());
    // Dans un `set` de date et dans un `return`.
    refused("postpone", &[id(item), int(4_000_000)], overflow());
    refused("postpone", &[id(item), int(i64::MIN)], overflow());
    // Mise à jour incrémentale : le `set` lit la ligne qu'il modifie.
    app.act("bump", &[id(item), int(5)], Some(user)).unwrap();
    app.act("bump", &[id(item), int(-1)], Some(user)).unwrap();
    assert_eq!(app.view("worth", &[], user), Ok(vec![vec![int(14 * 12), int(14 * 12)]]));
    assert_eq!(app.act("postpone", &[id(item), int(3)], Some(user)), Ok(vec![day(3)]));
    let row = app
        .view("calc", &[id(item), int(0), Value::Null], user)
        .unwrap()
        .remove(0);
    assert_eq!(row[9], int(3));
    // Chaque ligne de la mise à jour lit sa propre valeur.
    app.act("bump_all", &[int(100)], Some(user)).unwrap();
    assert_eq!(
        app.view("worth", &[], user),
        Ok(vec![vec![int(114 * 12 + 101), int(114 * 12)]])
    );
}

#[test]
fn a_computed_bound_reads_only_the_rows_it_selects() {
    let (app, user) = app("arith-bound");
    let ids: Vec<u64> = [-30, -8, -7, -1, 0, 3]
        .into_iter()
        .map(|d| add(&app, user, 1, 1, Value::Null, day(d)))
        .collect();
    add(&app, user, 1, 1, Value::Null, Value::Null);
    let recent = |days: i64| {
        let r = app.view_at("recent", &[int(days)], Some(user), None).unwrap();
        (
            r.rows.into_iter().map(|r| r[0].clone()).collect::<Vec<_>>(),
            r.rows_read,
        )
    };
    // `today() - 7` borne le parcours : quatre lignes rendues, quatre lues.
    assert_eq!(recent(7), (ids[2..].iter().map(|i| id(*i)).collect(), 4));
    assert_eq!(recent(0), (ids[4..].iter().map(|i| id(*i)).collect(), 2));
    assert_eq!(recent(-3), (vec![id(ids[5])], 1));
    assert_eq!(recent(-4), (vec![], 0));
    // Deux bornes calculées, avec pagination par curseur.
    let p1 = app.view_at("window", &[int(8)], Some(user), None).unwrap();
    assert_eq!(p1.rows, [[id(ids[2])], [id(ids[3])]]);
    let p2 = app
        .view_at("window", &[int(8)], Some(user), p1.next_cursor.as_deref())
        .unwrap();
    assert_eq!(p2.rows, [[id(ids[4])], [id(ids[5])]]);
    assert_eq!(p2.next_cursor, None);
    // Une borne nulle ne sélectionne rien, comme un paramètre nul.
    let none = app.view_at("window", &[Value::Null], Some(user), None).unwrap();
    assert_eq!((none.rows.len(), none.rows_read), (0, 0));
}

#[test]
fn sum_of_a_product() {
    let (app, user) = app("arith-sum");
    assert_eq!(app.view("worth", &[], user), Ok(vec![vec![int(0), Value::Null]]));
    add(&app, user, 3, 100, Value::Null, Value::Null);
    add(&app, user, 2, 250, Value::Null, Value::Null);
    let cheap = add(&app, user, 1, 5, Value::Null, Value::Null);
    assert_eq!(app.view("worth", &[], user), Ok(vec![vec![int(805), int(500)]]));
    // Le produit sert aussi de filtre, appliqué après la lecture de l'index.
    let rich = app.view("rich", &[int(300)], user).unwrap();
    assert_eq!(rich.len(), 2);
    assert!(!rich.contains(&vec![id(cheap)]));
}

/// Une somme qui dépasse un `int` échoue avec `overflow` : elle ne sature pas.
#[test]
fn sum_overflow_fails() {
    let (app, user) = app("arith-sum-overflow");
    add(&app, user, i64::MAX, 1, Value::Null, Value::Null);
    add(&app, user, 1, 1, Value::Null, Value::Null);
    assert_eq!(app.view("worth", &[], user), Err(ExecError::Failed("overflow".into())));
}
