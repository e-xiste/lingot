//! Décimaux à l'exécution : calculs exacts, arrondi au plus proche (moitié
//! loin de zéro), bornes de 64 bits, débordements et division par zéro, puis
//! les entrées (texte, JSON) et les sorties (JSON) d'un paramètre décimal.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::ExecError;
use lingot_exec::bind::{json_value, param_from_json, param_from_text};
use lingot_exec::jobs::{Stored, stored};
use lingot_store::Store;
use lingot_syntax::json;

const TOML: &str = "name = \"lines\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/lines.redb\"\n";

const SOURCE: &str = "
table lines (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  price decimal(2) not null,
  rate decimal(4) not null,
  qty int not null,
  opt decimal(2)
);
action add(price decimal(2), rate decimal(4), qty int, opt decimal(2) = null) as
begin
  let id = insert into lines (owner, price, rate, qty, opt)
           values (session.user_id, :price, :rate, :qty, :opt) returning id;
  return :id as id;
end;
policy add: authenticated;
action reprice(id id, factor decimal(4), floor int) as
begin
  check round(:factor, 2) > 0 else 'bad_factor';
  update lines set price = round(price * :factor, 2), opt = :floor where id = :id and owner = session.user_id;
end;
policy reprice: authenticated;
action share(id id, parts int) as
begin
  update lines set price = round(price / :parts, 2) where id = :id and owner = session.user_id;
end;
policy share: authenticated;
view calc(id id, p decimal(2), n int) returns one as
  select l.price + :p as plus, l.price - :n as minus_int, :n + l.price as int_plus, -l.price as neg,
         l.price * l.qty as times_int, l.price * l.rate as product,
         round(l.price * l.rate, 2) as tax, round(l.price, 0) as whole, round(l.price, 4) as wide,
         round(l.rate, 2) as narrow, round(l.price / l.rate, 2) as ratio, round(l.price / l.qty, 2) as per_unit,
         round(:n / l.qty, 3) as int_div, round(l.price / l.qty, 0) as whole_div,
         l.opt + 1 as null_plus, round(l.opt / l.qty, 2) as null_div, coalesce(l.opt, 0) as or_zero,
         l.price > :n as above, l.price = :p as same, :n <= l.price as below,
         'p=' || l.price || ' r=' || l.rate as shown
  from lines l where l.id = :id and l.owner = session.user_id;
policy calc: authenticated;
view rnd(id id, x decimal(4), d decimal(4)) returns one as
  select round(:x, 0) as r0, round(:x, 2) as r2, round(:x / :d, 0) as q0, round(:x / :d, 4) as q4,
         round(:x * :d, 4) as m4, round(:x * :d, 0) as m0
  from lines l where l.id = :id and l.owner = session.user_id;
policy rnd: authenticated;
view widen(id id, x decimal(4)) returns one as
  select round(:x, 9) as wide from lines l where l.id = :id and l.owner = session.user_id;
policy widen: authenticated;
view totals() returns one as
  select sum(l.price) as total, min(l.price) as lo, max(l.price) as hi, count(*) as n,
         round(sum(l.price) / count(*), 2) as mean, sum(l.price * l.qty) as worth
  from lines l where l.owner = session.user_id;
policy totals: authenticated;
view taxed(floor decimal(2)) as
  select l.id, round(l.price * l.rate, 2) as tax from lines l
  where l.owner = session.user_id and round(l.price * l.rate, 2) >= :floor
  order by l.price desc, l.id limit 100;
policy taxed: authenticated;
view priced(lo decimal(2), hi int) as
  select l.id, l.price from lines l
  where l.owner = session.user_id and l.price > :lo and l.price <= :hi
  order by l.price, l.id page 2;
policy priced: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    app_with(name, SOURCE)
}

fn app_with(name: &str, source: &str) -> (App, u64) {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source.into())],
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

/// Un décimal à l'exécution : l'entier mis à l'échelle.
fn int(n: i64) -> Value {
    Value::Int(n)
}

fn add(app: &App, user: u64, price: i64, rate: i64, qty: i64, opt: Value) -> u64 {
    match app
        .act("add", &[int(price), int(rate), int(qty), opt], Some(user))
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
fn decimal_arithmetic_is_exact() {
    let (app, user) = app("dec-calc");
    // 12.50, taux 0.0550, 3 unités.
    let line = add(&app, user, 1250, 550, 3, Value::Null);
    let row = app.view("calc", &[id(line), int(75), int(2)], user).unwrap().remove(0);
    assert_eq!(
        row,
        vec![
            int(1325),          // 12.50 + 0.75
            int(1050),          // 12.50 - 2
            int(1450),          // 2 + 12.50
            int(-1250),         // -12.50
            int(3750),          // 12.50 * 3
            int(687_500),       // 12.50 * 0.0550 = 0.687500 (6 décimales)
            int(69),            // round(0.6875, 2) = 0.69
            int(13),            // round(12.50, 0) = 13 : la moitié s'éloigne de zéro
            int(125_000),       // round(12.50, 4) = 12.5000
            int(6),             // round(0.0550, 2) = 0.06
            int(22_727),        // round(12.50 / 0.0550, 2) = 227.27
            int(417),           // round(12.50 / 3, 2) = 4.17
            int(667),           // round(2 / 3, 3) = 0.667
            int(4),             // round(12.50 / 3, 0) = 4
            Value::Null,        // null + 1
            Value::Null,        // round(null / 3, 2)
            int(0),             // coalesce(null, 0)
            Value::Bool(true),  // 12.50 > 2
            Value::Bool(false), // 12.50 = 0.75
            Value::Bool(true),  // 2 <= 12.50
            text("p=12.50 r=0.0550"),
        ]
    );
    // Négatif : mêmes règles, symétriques.
    let debt = add(&app, user, -1250, 550, 3, int(-5));
    let row = app
        .view("calc", &[id(debt), int(-1250), int(-13)], user)
        .unwrap()
        .remove(0);
    assert_eq!(row[6], int(-69)); // round(-0.6875, 2)
    assert_eq!(row[7], int(-13)); // round(-12.50, 0)
    assert_eq!(row[11], int(-417)); // round(-12.50 / 3, 2)
    assert_eq!(row[12], int(-4333)); // round(-13 / 3, 3)
    assert_eq!(row[13], int(-4)); // round(-4.1666, 0)
    assert_eq!(row[14], int(95)); // -0.05 + 1
    assert_eq!(row[15], int(-2)); // round(-0.05 / 3, 2) = -0.02
    assert_eq!(row[17..20], [Value::Bool(true), Value::Bool(true), Value::Bool(true)]);
    assert_eq!(row[20], text("p=-12.50 r=0.0550"));
}

#[test]
fn rounding_is_half_away_from_zero() {
    let (app, user) = app("dec-round");
    let line = add(&app, user, 0, 0, 1, Value::Null);
    let rnd = |x: i64, d: i64| {
        app.view("rnd", &[id(line), int(x), int(d)], user)
            .map(|mut r| r.remove(0))
    };
    // (x en decimal(4), round(x, 0), round(x, 2))
    for (x, r0, r2) in [
        (5_000, 1, 50),      // 0.5
        (-5_000, -1, -50),   // -0.5
        (25_000, 3, 250),    // 2.5
        (-25_000, -3, -250), // -2.5
        (24_999, 2, 250),    // 2.4999
        (-24_999, -2, -250), // -2.4999
        (4_999, 0, 50),      // 0.4999
        (-4_999, 0, -50),    // -0.4999
        (14_950, 1, 150),    // 1.4950 : moitié au centième
        (-14_950, -1, -150), // -1.4950
        (14_949, 1, 149),    // 1.4949
        (-14_949, -1, -149), // -1.4949
        (50, 0, 1),          // 0.0050
        (-50, 0, -1),        // -0.0050
        (49, 0, 0),          // 0.0049
        (0, 0, 0),
        (i64::MAX, 922_337_203_685_478, 92_233_720_368_547_758),
        (i64::MIN, -922_337_203_685_478, -92_233_720_368_547_758),
    ] {
        let row = rnd(x, 10_000).unwrap();
        assert_eq!((&row[0], &row[1]), (&int(r0), &int(r2)), "{x}");
    }
    // Quotients : (x, d, round(x / d, 0), round(x / d, 4)).
    for (x, d, q0, q4) in [
        (10_000, 30_000, 0, 3_333), // 1 / 3
        (20_000, 30_000, 1, 6_667), // 2 / 3
        (-20_000, 30_000, -1, -6_667),
        (20_000, -30_000, -1, -6_667),
        (-20_000, -30_000, 1, 6_667),
        (50_000, 20_000, 3, 25_000), // 5 / 2 = 2.5
        (-50_000, 20_000, -3, -25_000),
        (50_000, -20_000, -3, -25_000),
        (10_000, 80_000, 0, 1_250), // 0.125
        (1, 20_000, 0, 1),          // 0.00005 : la moitié du dernier chiffre
        (-1, 20_000, 0, -1),
        (1, 20_001, 0, 0),
        (0, 7, 0, 0),
    ] {
        let row = rnd(x, d).unwrap();
        assert_eq!((&row[2], &row[3]), (&int(q0), &int(q4)), "{x} / {d}");
    }
    // Produits : le produit exact (8 décimales), puis l'arrondi.
    for (x, d, m4, m0) in [
        (15_000, 15_000, 22_500, 2), // 1.5 * 1.5 = 2.25
        (1, 5_000, 1, 0),            // 0.0001 * 0.5 = 0.00005
        (-1, 5_000, -1, 0),
        (1, 4_999, 0, 0),
        (25_000, 10_000, 25_000, 3), // 2.5
        (-25_000, 10_000, -25_000, -3),
        (-25_000, -10_000, 25_000, 3),
    ] {
        let row = rnd(x, d).unwrap();
        assert_eq!((&row[4], &row[5]), (&int(m4), &int(m0)), "{x} * {d}");
    }
}

#[test]
fn overflow_and_division_by_zero_stop_the_view() {
    let (app, user) = app("dec-overflow");
    let line = add(&app, user, 100, 10_000, 1, Value::Null);
    let rnd = |x: i64, d: i64| {
        app.view("rnd", &[id(line), int(x), int(d)], user)
            .map(|mut r| r.remove(0))
    };
    // Division par zéro : le code que rend déjà un `int`.
    assert_eq!(rnd(10_000, 0), Err(failed("division_by_zero")));
    assert_eq!(rnd(0, 0), Err(failed("division_by_zero")));
    // Le produit passe par 128 bits : la borne multipliée par 1.0000 tient.
    assert_eq!(rnd(i64::MAX, 10_000).unwrap()[4], int(i64::MAX));
    assert_eq!(rnd(i64::MIN, 10_000).unwrap()[4], int(i64::MIN));
    assert_eq!(rnd(i64::MAX, 10_001), Err(overflow()));
    assert_eq!(rnd(i64::MIN, -10_000), Err(overflow()));
    // Le quotient aussi : `MAX / 0.0001` déborde à 4 décimales.
    assert_eq!(rnd(i64::MAX, 1), Err(overflow()));
    // Vers plus de décimales : exact, ou débordement.
    let widen = |x: i64| app.view("widen", &[id(line), int(x)], user).map(|mut r| r.remove(0));
    assert_eq!(widen(12_345), Ok(vec![int(1_234_500_000)]));
    assert_eq!(widen(-1), Ok(vec![int(-100_000)]));
    assert_eq!(widen(92_233_720_368_547), Ok(vec![int(9_223_372_036_854_700_000)]));
    assert_eq!(widen(92_233_720_368_548), Err(overflow()));
    assert_eq!(widen(i64::MIN), Err(overflow()));
    // Un `int` promu, une somme, un produit par un `int`.
    let calc = |p: i64, n: i64| app.view("calc", &[id(line), int(p), int(n)], user);
    assert_eq!(calc(i64::MAX, 0), Err(overflow()));
    assert_eq!(calc(i64::MIN, 0).map(|_| ()), Ok(()));
    let big = add(&app, user, i64::MAX, 0, 2, Value::Null);
    assert_eq!(app.view("totals", &[], user), Err(overflow()));
    assert_eq!(calc(0, 0).map(|_| ()), Ok(()));
    // Borne d'index promue (`:hi` est un `int`) : jusqu'à la dernière valeur
    // qui tient ; au-delà, la borne est plus grande que tout décimal et ne
    // retient rien (rapport n° 26, B1 : elle répondait `overflow`).
    assert_eq!(
        app.view("priced", &[int(i64::MAX - 7), int(92_233_720_368_547_758)], user),
        Ok(vec![])
    );
    let all = vec![vec![id(line), int(100)], vec![id(big), int(i64::MAX)]];
    assert_eq!(
        app.view("priced", &[int(0), int(92_233_720_368_547_759)], user),
        Ok(all.clone())
    );
    assert_eq!(app.view("priced", &[int(0), int(i64::MAX)], user), Ok(all));
}

#[test]
fn sums_bounds_filters_and_pages_follow_the_numeric_order() {
    let (app, user) = app("dec-sum");
    let prices = [1250, -5, 999, 0, -300, 1250, 5];
    let ids: Vec<u64> = prices
        .iter()
        .map(|p| add(&app, user, *p, 2_000, 2, Value::Null))
        .collect();
    assert_eq!(
        app.view("totals", &[], user).unwrap().remove(0),
        vec![
            int(3199), // 31.99
            int(-300), // -3.00
            int(1250), // 12.50
            int(7),
            int(457),  // 31.99 / 7 = 4.57
            int(6398), // somme des prix * 2
        ]
    );
    // Filtre sur un calcul arrondi, tri décroissant par prix.
    let rows = app.view("taxed", &[int(1)], user).unwrap();
    assert_eq!(
        rows,
        vec![
            vec![id(ids[0]), int(250)],
            vec![id(ids[5]), int(250)],
            vec![id(ids[2]), int(200)], // 9.99 * 0.2 = 1.998
            vec![id(ids[6]), int(1)],   // 0.05 * 0.2 = 0.01
        ]
    );
    // -0.05 * 0.2 = -0.01 ; -3.00 * 0.2 = -0.60 ; 0.05 * 0.2 = 0.01.
    let rows = app.view("taxed", &[int(-1)], user).unwrap();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[5], vec![id(ids[1]), int(-1)]);
    // Bornes d'index : `lo` exclu en decimal(2), `hi` compris en `int` promu ;
    // l'ordre est numérique, négatifs compris, et le curseur le suit.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let r = app
            .view_at("priced", &[int(-300), int(10)], Some(user), cursor.as_deref())
            .unwrap();
        pages += 1;
        assert!(r.rows.len() <= 2);
        seen.extend(r.rows.iter().map(|row| row[1].clone()));
        match r.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert_eq!(seen, [int(-5), int(0), int(5), int(999)]);
    assert_eq!(pages, 2);
    // Peu de lignes lues : la plage est bornée par l'index, pas filtrée.
    let r = app.view_at("priced", &[int(900), int(10)], Some(user), None).unwrap();
    assert_eq!(r.rows, vec![vec![id(ids[2]), int(999)]]);
    assert!(r.rows_read <= 2, "{}", r.rows_read);
}

#[test]
fn actions_round_on_write_and_fail_without_writing() {
    let (app, user) = app("dec-action");
    let line = add(&app, user, 999, 2_000, 1, Value::Null);
    let price = |app: &App| app.view("calc", &[id(line), int(0), int(0)], user).unwrap()[0][0].clone();
    // 9.99 * 1.0550 = 10.539450 → 10.54 ; `opt` reçoit un `int` promu.
    app.act("reprice", &[id(line), int(10_550), int(7)], Some(user))
        .unwrap();
    assert_eq!(price(&app), int(1054));
    let row = app.view("calc", &[id(line), int(0), int(0)], user).unwrap().remove(0);
    assert_eq!(row[14], int(800)); // opt = 7.00, + 1
    // 10.54 / 3 = 3.5133 → 3.51 ; 3.51 / 2 = 1.755 → 1.76.
    app.act("share", &[id(line), int(3)], Some(user)).unwrap();
    assert_eq!(price(&app), int(351));
    app.act("share", &[id(line), int(2)], Some(user)).unwrap();
    assert_eq!(price(&app), int(176));
    // Échecs : rien n'est écrit.
    let refused = |action: &str, params: &[Value], want: ExecError| {
        let before = app.fingerprint();
        assert_eq!(app.act(action, params, Some(user)), Err(want), "{action}");
        assert!(before == app.fingerprint(), "{action} wrote something");
    };
    refused("share", &[id(line), int(0)], failed("division_by_zero"));
    refused("reprice", &[id(line), int(49), int(1)], failed("bad_factor"));
    // Le produit passe par 128 bits : un facteur énorme sur un petit prix
    // tient encore, et s'écrit.
    refused("reprice", &[id(line), int(i64::MAX), int(i64::MAX)], overflow());
    refused("reprice", &[id(line), int(10_000), int(i64::MAX)], overflow());
    assert_eq!(price(&app), int(176));
    // Les codes annoncés par l'action nomment ces échecs.
    let a = &app.p.actions[app.p.action("share").unwrap()];
    assert!(a.error_codes.iter().any(|c| c == "division_by_zero") && a.error_codes.iter().any(|c| c == "overflow"));
}

fn def(ty: ColType, required: bool) -> ParamDef {
    ParamDef {
        name: "price".into(),
        ty,
        required,
        nullable: !required,
        default: Value::Null,
    }
}

#[test]
fn text_inputs_are_strict() {
    let price = def(ColType::Decimal(2), true);
    for (raw, want) in [
        ("12.50", 1250),
        ("12.5", 1250),
        ("12", 1200),
        ("-0.5", -50),
        ("0.05", 5),
        ("-3", -300),
        ("92233720368547758.07", i64::MAX),
        ("-92233720368547758.08", i64::MIN),
    ] {
        for form in [false, true] {
            assert_eq!(param_from_text(&price, Some(raw), &[], form), Ok(int(want)), "{raw}");
        }
    }
    for raw in [
        "12.505",
        "12.500",
        "1e2",
        "1E2",
        "1.5e1",
        " 12.5",
        "12.5 ",
        "12 .5",
        "12,5",
        "1,250.00",
        "1 250.00",
        "1_250",
        "+12.5",
        ".5",
        "5.",
        "-.5",
        "-",
        "--5",
        "abc",
        "0x1F",
        "NaN",
        "Infinity",
        "12.5.0",
        "12.50 €",
        "$12.50",
        "92233720368547758.08",
        "-92233720368547758.09",
        "on",
    ] {
        let bad = param_from_text(&price, Some(raw), &[], true).unwrap_err();
        assert_eq!(bad.param, "price", "{raw}");
        assert_eq!(
            bad.expected,
            "decimal(2): digits, then optionally a point and 1 to 2 digit(s), like 12.50; no exponent, space, comma or thousands separator, required",
            "{raw}"
        );
    }
    // Vide ou absent : requis.
    assert!(param_from_text(&price, Some(""), &[], true).is_err());
    assert!(param_from_text(&price, None, &[], true).is_err());
    // Facultatif : le défaut.
    let optional = ParamDef {
        default: int(999),
        ..def(ColType::Decimal(2), false)
    };
    assert_eq!(param_from_text(&optional, None, &[], false), Ok(int(999)));
    assert_eq!(param_from_text(&optional, Some(""), &[], true), Ok(int(999)));
    // Chaque échelle lit ses décimales, pas une de plus.
    for s in 1..=9u8 {
        let d = def(ColType::Decimal(s), true);
        let exact = format!("1.{}", "5".repeat(usize::from(s)));
        assert!(param_from_text(&d, Some(&exact), &[], false).is_ok(), "{exact}");
        let bad = param_from_text(&d, Some(&format!("{exact}5")), &[], false).unwrap_err();
        assert!(bad.expected.starts_with(&format!("decimal({s}): ")), "{}", bad.expected);
        assert!(bad.expected.contains(&format!("1 to {s} digit(s)")), "{}", bad.expected);
    }
}

#[test]
fn json_inputs_are_read_from_the_text_of_the_number() {
    let price = def(ColType::Decimal(2), true);
    let read = |body: &str| {
        let j = json::parse(body.as_bytes()).unwrap_or_else(|| panic!("not JSON: {body}"));
        param_from_json(&price, j.get("price"), &[])
    };
    for (body, want) in [
        ("{\"price\":\"12.50\"}", 1250),
        ("{\"price\":\"12.5\"}", 1250),
        ("{\"price\":12.5}", 1250),
        ("{\"price\":12.50}", 1250),
        ("{\"price\":12}", 1200),
        ("{\"price\":-0.5}", -50),
        ("{\"price\":\"-0.05\"}", -5),
        // Lu sur le texte, jamais par un flottant : 0.1 + 0.2 n'existe pas,
        // et les 19 chiffres de la borne se relisent tous.
        ("{\"price\":0.07}", 7),
        ("{\"price\":1.15}", 115),
        ("{\"price\":92233720368547758.07}", i64::MAX),
        ("{\"price\":-92233720368547758.08}", i64::MIN),
        ("{\"price\":\"92233720368547758.07\"}", i64::MAX),
        ("{\"price\":9007199254740993}", 900_719_925_474_099_300),
    ] {
        assert_eq!(read(body), Ok(int(want)), "{body}");
    }
    for body in [
        "{\"price\":12.505}",
        "{\"price\":\"12.505\"}",
        "{\"price\":12.500}",
        "{\"price\":1e2}",
        "{\"price\":1E2}",
        "{\"price\":1.5e1}",
        "{\"price\":125e-1}",
        "{\"price\":\"1e2\"}",
        "{\"price\":\"12,5\"}",
        "{\"price\":\" 12.5\"}",
        "{\"price\":\"+12.5\"}",
        "{\"price\":\"\"}",
        "{\"price\":true}",
        "{\"price\":null}",
        "{\"price\":[12.5]}",
        "{\"price\":{\"amount\":12.5}}",
        "{\"other\":1}",
        "{\"price\":92233720368547758.08}",
    ] {
        let bad = read(body).unwrap_err();
        assert_eq!(
            bad.expected,
            "JSON string or number: decimal(2): digits, then optionally a point and 1 to 2 digit(s), like 12.50; no exponent, space, comma or thousands separator, required",
            "{body}"
        );
    }
    // Un `int` ne reçoit ni décimal ni chaîne : inchangé.
    let qty = def(ColType::Int, true);
    let j = json::parse(b"{\"a\":1.5,\"b\":\"1\",\"c\":3}").unwrap();
    assert!(param_from_json(&qty, j.get("a"), &[]).is_err());
    assert!(param_from_json(&qty, j.get("b"), &[]).is_err());
    assert_eq!(param_from_json(&qty, j.get("c"), &[]), Ok(int(3)));
}

#[test]
// Nombres JSON écrits à la lettre depuis le 29 décembre 2026 (#37) ; des
// chaînes avant.
fn json_outputs_are_numbers_with_every_digit() {
    let shown = |n: i64, ty: ColType| {
        let mut out = String::new();
        json_value(&int(n), &Ty::Scalar(ty), &[], &mut out);
        out
    };
    assert_eq!(shown(1250, ColType::Decimal(2)), "12.50");
    assert_eq!(shown(5, ColType::Decimal(2)), "0.05");
    assert_eq!(shown(-300, ColType::Decimal(2)), "-3.00");
    assert_eq!(shown(0, ColType::Decimal(4)), "0.0000");
    assert_eq!(shown(i64::MAX, ColType::Decimal(2)), "92233720368547758.07");
    assert_eq!(shown(i64::MIN, ColType::Decimal(9)), "-9223372036.854775808");
    // Un `int` reste un nombre.
    assert_eq!(shown(1250, ColType::Int), "1250");
    let mut out = String::new();
    json_value(&Value::Null, &Ty::Scalar(ColType::Decimal(2)), &[], &mut out);
    assert_eq!(out, "null");
    // Une liste de valeurs nues.
    let mut out = String::new();
    json_value(
        &Value::List(vec![vec![int(150)], vec![Value::Null], vec![int(-1)]]),
        &Ty::Values(ColType::Decimal(2)),
        &[],
        &mut out,
    );
    assert_eq!(out, "[1.50,null,-0.01]");
}

/// Le paramètre décimal d'un appel sortant garde son échelle dans la file :
/// si la déclaration en change, le travail ne se lit plus.
#[test]
fn a_queued_decimal_keeps_its_scale() {
    let kept = stored(&int(-1250), ColType::Decimal(2), &[]).unwrap();
    assert_eq!(kept, Stored::Dec(-1250, 2));
    assert_eq!(stored(&int(-1250), ColType::Int, &[]), Some(Stored::Int(-1250)));
    let job = |v: Stored| lingot_exec::jobs::Job {
        id: 1,
        effect: "e".into(),
        params: vec![v],
        names: vec!["price".into()],
        attempts: 0,
        next_at: 0,
        state: lingot_exec::jobs::State::Pending,
        last_status: 0,
        created_at: 0,
        finished_at: 0,
        user: None,
    };
    let j = job(kept);
    let back = lingot_exec::jobs::Job::decode(1, &j.encode()).unwrap();
    assert_eq!(back, j);
    assert_eq!(
        back.values(&[def(ColType::Decimal(2), true)], &[]),
        Some(vec![int(-1250)])
    );
    assert_eq!(back.values(&[def(ColType::Decimal(4), true)], &[]), None);
    assert_eq!(back.values(&[def(ColType::Int, true)], &[]), None);
    assert_eq!(job(Stored::Int(5)).values(&[def(ColType::Decimal(2), true)], &[]), None);
}

/// Rapport n° 26 : des sommes et des comparaisons aux bornes de 64 bits.
const BOUNDS: &str = "
table big (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  grp int not null,
  v decimal(2) not null,
  n int not null
);
action put(grp int, v decimal(2), n int) as
begin
  insert into big (owner, grp, v, n) values (session.user_id, :grp, :v, :n);
end;
policy put: authenticated;
view grp_totals(g int) returns one as
  select sum(b.v) as total, sum(b.n) as itotal, count(*) as rows_n
  from big b where b.owner = session.user_id and b.grp = :g;
policy grp_totals: authenticated;
view below(n int) as
  select b.id, b.v from big b where b.owner = session.user_id and b.v <= :n
  order by b.v, b.id page 50;
policy below: authenticated;
view above(n int) as
  select b.id, b.v from big b where b.owner = session.user_id and b.v > :n
  order by b.v, b.id page 50;
policy above: authenticated;
view exact(n int) as
  select b.id, b.v from big b where b.owner = session.user_id and b.v = :n
  order by b.v, b.id page 50;
policy exact: authenticated;
view within(lo int, hi int) as
  select b.id, b.v from big b where b.owner = session.user_id and b.v between :lo and :hi
  order by b.v, b.id page 50;
policy within: authenticated;
view cmp(a decimal(2), n int) returns one as
  select :a < :n as lt, :a <= :n as le, :a = :n as eq, :a <> :n as ne, :a > :n as gt, :a >= :n as ge,
         :n > :a as rev, :a between :n and :n as btw, :a between 0 and :n as upto,
         round(:a, 9) = round(:a, 9) as same
  from big b where b.id = 1 and b.owner = session.user_id;
policy cmp: authenticated;
view plus(a decimal(2), n int) returns one as
  select :a + :n as total from big b where b.id = 1 and b.owner = session.user_id;
policy plus: authenticated;
page \"/login\" () render \"login.html\";
";

/// M1 : le total d'un `sum` ne dépend pas de l'ordre de lecture. MAX, MAX,
/// MIN et MIN, MAX, MAX ont le même total, qui tient sur 64 bits ; seule la
/// somme partielle MAX + MAX en sortait. Même chose pour un `int`.
#[test]
fn a_sum_judges_only_its_total() {
    let (app, user) = app_with("dec-sum-order", BOUNDS);
    let put = |grp: i64, v: i64| {
        app.act("put", &[int(grp), int(v), int(v)], Some(user)).unwrap();
    };
    for v in [i64::MAX, i64::MAX, i64::MIN] {
        put(1, v);
    }
    for v in [i64::MIN, i64::MAX, i64::MAX] {
        put(2, v);
    }
    // Total nul en passant par ±1,2·10^17 : l'ordre trié ne protégeait pas
    // non plus (rapport : `GET /api/gs/60`).
    for v in [
        -6_000_000_000_000_000_000,
        -6_000_000_000_000_000_000,
        6_000_000_000_000_000_000,
        6_000_000_000_000_000_000,
    ] {
        put(3, v);
    }
    let total = |g: i64| app.view("grp_totals", &[int(g)], user).map(|mut r| r.remove(0));
    let want = vec![int(i64::MAX - 1), int(i64::MAX - 1), int(3)];
    assert_eq!(total(1), Ok(want.clone()));
    assert_eq!(total(2), Ok(want));
    assert_eq!(total(3), Ok(vec![int(0), int(0), int(4)]));
    // Un total qui ne tient pas sur 64 bits reste un débordement, dans un
    // sens comme dans l'autre.
    put(4, i64::MAX);
    put(4, 1);
    assert_eq!(total(4), Err(overflow()));
    put(5, i64::MIN);
    put(5, -1);
    assert_eq!(total(5), Err(overflow()));
    // Groupe vide : `null`, comme avant.
    assert_eq!(total(6), Ok(vec![Value::Null, Value::Null, int(0)]));
}

/// B1 : comparer un décimal à un `int` trop grand pour son échelle est une
/// comparaison exacte (vrai ou faux), filtrée ou bornée par l'index ; une
/// addition qui déborde reste `overflow`.
#[test]
fn comparing_with_a_huge_int_never_overflows() {
    let (app, user) = app_with("dec-cmp-huge", BOUNDS);
    let mut ids = Vec::new();
    for v in [i64::MIN, -5, 0, 500, i64::MAX] {
        app.act("put", &[int(0), int(v), int(0)], Some(user)).unwrap();
        ids.push(ids.len() as u64 + 1);
    }
    let rows = |name: &str, params: &[Value]| -> Vec<i64> {
        app.view(name, params, user)
            .unwrap_or_else(|e| panic!("{name} {params:?}: {e:?}"))
            .into_iter()
            .map(|r| match r[1] {
                Value::Int(n) => n,
                ref other => panic!("{other:?}"),
            })
            .collect()
    };
    let all = vec![i64::MIN, -5, 0, 500, i64::MAX];
    // 92233720368547758 tient à l'échelle 2 ; 92233720368547759 non.
    let fits = 92_233_720_368_547_758;
    assert_eq!(rows("below", &[int(fits)]), all[..4]);
    for huge in [fits + 1, i64::MAX] {
        assert_eq!(rows("below", &[int(huge)]), all, "{huge}");
        assert_eq!(rows("above", &[int(huge)]), Vec::<i64>::new(), "{huge}");
        assert_eq!(rows("exact", &[int(huge)]), Vec::<i64>::new(), "{huge}");
        assert_eq!(rows("within", &[int(0), int(huge)]), all[2..], "{huge}");
        assert_eq!(rows("within", &[int(huge), int(huge)]), Vec::<i64>::new(), "{huge}");
    }
    for tiny in [-fits - 1, i64::MIN] {
        assert_eq!(rows("below", &[int(tiny)]), Vec::<i64>::new(), "{tiny}");
        assert_eq!(rows("above", &[int(tiny)]), all, "{tiny}");
        assert_eq!(rows("exact", &[int(tiny)]), Vec::<i64>::new(), "{tiny}");
        assert_eq!(rows("within", &[int(tiny), int(0)]), all[..3], "{tiny}");
        assert_eq!(rows("within", &[int(tiny), int(i64::MAX)]), all, "{tiny}");
    }
    // Hors index : deux paramètres comparés.
    let cmp = |a: i64, n: i64| app.view("cmp", &[int(a), int(n)], user).map(|mut r| r.remove(0));
    let b = Value::Bool;
    // lt, le, eq, ne, gt, ge, rev, btw, upto, same
    assert_eq!(
        cmp(500, i64::MAX),
        Ok(vec![
            b(true),
            b(true),
            b(false),
            b(true),
            b(false),
            b(false),
            b(true),
            b(false),
            b(true),
            b(true)
        ])
    );
    assert_eq!(
        cmp(i64::MAX, fits + 1),
        Ok(vec![
            b(true),
            b(true),
            b(false),
            b(true),
            b(false),
            b(false),
            b(true),
            b(false),
            b(true),
            b(true)
        ])
    );
    assert_eq!(
        cmp(-5, i64::MIN),
        Ok(vec![
            b(false),
            b(false),
            b(false),
            b(true),
            b(true),
            b(true),
            b(false),
            b(false),
            b(false),
            b(true)
        ])
    );
    // Une addition qui sort des 64 bits, elle, déborde.
    let plus = |a: i64, n: i64| app.view("plus", &[int(a), int(n)], user).map(|mut r| r.remove(0));
    assert_eq!(plus(500, i64::MAX), Err(overflow()));
    assert_eq!(plus(0, fits + 1), Err(overflow()));
    assert_eq!(plus(7, fits), Ok(vec![int(fits * 100 + 7)]));
}
