//! Le type `decimal(s)` à la compilation : chaque forme admise et son type,
//! chaque forme refusée et son code.

use lingot_check::ir::{Access, CExpr, ColType, RoundOp, Ty, UnOp};
use lingot_check::{SourceSet, check};
use lingot_store::schema::DefaultKind;
use lingot_store::value::Value;

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n";

const TABLES: &str = "
table items (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null,
  price decimal(2) not null default 0,
  rate decimal(4) not null default 0.2,
  big decimal(9) not null default 1,
  opt decimal(2),
  qty int not null default 1
);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into())],
        ..Default::default()
    }
}

/// Une vue qui projette `expr` sous le nom `x`.
fn view(expr: &str) -> String {
    format!(
        "view v(p decimal(2), r decimal(4), n int) as select i.id, {expr} as x from items i where i.owner = session.user_id order by i.id limit 10;\npolicy v: authenticated;"
    )
}

/// Une vue dont `cond` est une condition de plus.
fn filter(cond: &str) -> String {
    format!(
        "view v(p decimal(2), r decimal(4), n int) as select i.id from items i where i.owner = session.user_id and {cond} order by i.id limit 10;\npolicy v: authenticated;"
    )
}

/// Une action dont `stmt` est l'instruction.
fn action(stmt: &str) -> String {
    format!(
        "action a(id id, p decimal(2), r decimal(4), n int) as begin {stmt} end;\npolicy a: exists (select 1 from items i where i.id = :id and i.owner = session.user_id);"
    )
}

fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// L'unique erreur d'une source fautive : code, position, message, correction.
fn one_error(extra: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert_eq!(res.errors.len(), 1, "{extra}\n{:#?}", res.errors);
    assert!(res.program.is_none());
    let e = res.errors[0].clone();
    assert!(
        !e.fix.is_empty() && !e.message.is_empty() && e.line > 0 && e.column > 0,
        "{e:?}"
    );
    e
}

fn plan(extra: &str) -> String {
    lingot_check::report::explain(&ok(extra), "v").unwrap().plan.join("\n")
}

const D2: ColType = ColType::Decimal(2);

#[test]
fn a_table_declares_decimal_columns_with_defaults() {
    let p = ok("");
    let t = &p.schema.tables[p.schema.table("items").unwrap()];
    let col = |name: &str| &t.cols[t.col(name).unwrap()];
    assert_eq!(col("price").ty, ColType::Decimal(2));
    assert_eq!(col("rate").ty, ColType::Decimal(4));
    assert_eq!(col("big").ty, ColType::Decimal(9));
    assert!(col("price").not_null && !col("opt").not_null);
    // Le défaut est écrit à l'échelle de la colonne : `0`, `0.2`, `1`.
    assert_eq!(col("price").default, DefaultKind::Const(Value::Int(0)));
    assert_eq!(col("rate").default, DefaultKind::Const(Value::Int(2_000)));
    assert_eq!(col("big").default, DefaultKind::Const(Value::Int(1_000_000_000)));
    assert_eq!(col("opt").default, DefaultKind::None);
    // Chaque échelle de 1 à 9, des défauts négatifs, un défaut nul.
    for s in 1..=9 {
        ok(&format!(
            "table t{s} (id id primary key, x decimal({s}) not null default -0.5, y decimal({s}) default null);"
        ));
    }
    // L'empreinte du schéma nomme l'échelle : en changer se voit.
    assert!(p.schema.fingerprint().0.contains("price Decimal(2) true"));
}

#[test]
fn accepted_expressions_and_their_types() {
    let cases: &[(&str, ColType)] = &[
        ("i.price", D2),
        ("i.rate", ColType::Decimal(4)),
        // `+` et `-` : même échelle, ou un `int` promu.
        ("i.price + i.price", D2),
        ("i.price - :p", D2),
        ("i.price + 1", D2),
        ("1 + i.price", D2),
        ("i.price - :n", D2),
        (":n + i.price", D2),
        ("i.price + i.qty", D2),
        ("i.qty - i.price", D2),
        // Un littéral décimal prend l'échelle de l'autre côté.
        ("i.price + 0.5", D2),
        ("0.5 + i.price", D2),
        ("i.price - 12.50", D2),
        ("i.rate + 0.0001", ColType::Decimal(4)),
        ("-0.5 + i.price", D2),
        ("-i.price", D2),
        ("-(i.price - :p)", D2),
        ("0.5 + 1", ColType::Decimal(1)),
        ("1.25 - 0.5", D2),
        // `*` : par un `int`, l'échelle reste ; par un décimal, elles s'ajoutent.
        ("i.price * 2", D2),
        ("2 * i.price", D2),
        ("i.price * :n", D2),
        ("i.qty * i.price", D2),
        ("i.price * i.rate", ColType::Decimal(6)),
        ("i.price * 1.5", ColType::Decimal(3)),
        ("i.price * i.price * i.rate", ColType::Decimal(8)),
        ("i.big * 3", ColType::Decimal(9)),
        // `round` : change d'échelle ; 0 rend un `int`.
        ("round(i.price * i.rate, 2)", D2),
        ("round(i.price * (1 + i.rate), 2)", D2),
        ("round(i.price, 2)", D2),
        ("round(i.price, 4)", ColType::Decimal(4)),
        ("round(i.rate, 2)", D2),
        ("round(i.price, 0)", ColType::Int),
        ("round(i.price, 9)", ColType::Decimal(9)),
        ("round(i.qty, 2)", D2),
        ("round(i.qty, 0)", ColType::Int),
        ("round(2.5, 0)", ColType::Int),
        ("round(i.price, 4) + i.rate", ColType::Decimal(4)),
        ("round(i.rate, 2) - i.price", D2),
        ("round(i.price, 0) % 2", ColType::Int),
        // La division : toujours sous `round`.
        ("round(i.price / i.rate, 2)", D2),
        ("round(i.price / :n, 2)", D2),
        ("round(:n / i.qty, 3)", ColType::Decimal(3)),
        ("round(i.price / i.qty, 0)", ColType::Int),
        ("round(i.rate / i.big, 9)", ColType::Decimal(9)),
        ("round((i.price + :p) / 2, 2)", D2),
        ("round(1 / 3, 4)", ColType::Decimal(4)),
        // Comparaisons : même échelle, ou un `int` promu.
        ("i.price > 1", ColType::Bool),
        ("1 < i.price", ColType::Bool),
        ("i.price = 9.99", ColType::Bool),
        ("9.9 <= i.price", ColType::Bool),
        ("i.price >= :p", ColType::Bool),
        ("i.price > :n", ColType::Bool),
        (":n > i.price", ColType::Bool),
        ("i.qty <> i.price", ColType::Bool),
        ("i.qty > 1.5", ColType::Bool),
        ("i.price <> -0.5", ColType::Bool),
        ("i.price between 1 and 9.5", ColType::Bool),
        ("i.price between :n and :p", ColType::Bool),
        ("i.price in (1, 2.5, 9.99, -3)", ColType::Bool),
        ("round(i.rate, 2) = i.price", ColType::Bool),
        ("i.rate = round(i.price, 4)", ColType::Bool),
        ("i.opt is null", ColType::Bool),
        // `coalesce`, `case`, `||`.
        ("coalesce(i.opt, 0)", D2),
        ("coalesce(i.opt, 0.5)", D2),
        ("coalesce(i.opt, i.price)", D2),
        ("coalesce(i.opt, i.qty)", D2),
        ("case when i.qty > 1 then i.price else 0 end", D2),
        ("case when i.qty > 1 then 1.5 else i.price end", D2),
        ("case when i.qty > 1 then i.price end", D2),
        ("'' || i.price", ColType::Text),
        ("i.name || ' ' || round(i.price * i.rate, 2) || ' EUR'", ColType::Text),
    ];
    let items: Vec<String> = cases
        .iter()
        .enumerate()
        .map(|(i, (e, _))| format!("{e} as c{i}"))
        .collect();
    let p = ok(&format!(
        "view v(p decimal(2), r decimal(4), n int) as select i.id, {} from items i where i.owner = session.user_id order by i.id limit 10;\npolicy v: authenticated;",
        items.join(", ")
    ));
    let out = &p.views[p.view("v").unwrap()].out;
    for (i, (e, ty)) in cases.iter().enumerate() {
        assert_eq!(out[i + 1].ty, Ty::Scalar(*ty), "{e}");
    }
}

#[test]
fn aggregates_keep_the_scale() {
    let p = ok(
        "view v() as select i.name, sum(i.price) as total, min(i.price) as lo, max(i.rate) as hi, count(i.opt) as n,
           sum(i.price * i.qty) as worth, sum(i.price) filter (where i.qty > 1) as some,
           round(sum(i.price) / count(*), 2) as mean, round(sum(i.price * i.rate), 2) as tax,
           coalesce(sum(i.opt), 0) as opt
         from items i where i.owner = session.user_id group by i.name order by i.name limit 10;
         policy v: authenticated;",
    );
    let out = &p.views[p.view("v").unwrap()].out;
    let types: Vec<Ty> = out[1..].iter().map(|f| f.ty.clone()).collect();
    assert_eq!(
        types,
        [
            Ty::Scalar(D2),
            Ty::Scalar(D2),
            Ty::Scalar(ColType::Decimal(4)),
            Ty::Scalar(ColType::Int),
            Ty::Scalar(D2),
            Ty::Scalar(D2),
            Ty::Scalar(D2),
            Ty::Scalar(D2),
            Ty::Scalar(D2),
        ]
    );
    // `sum` reste réservé aux nombres.
    let e = one_error(&view("0").replace("0 as x", "sum(i.name) as x"));
    assert_eq!(e.code, "E0205", "{e:?}");
}

#[test]
fn compiled_forms_are_exact() {
    let p = ok(&view("round(i.price * i.rate, 2)"));
    let q = &p.views[p.view("v").unwrap()].query;
    // Le produit puis l'arrondi, d'un seul tenant, sur 128 bits : 6 décimales
    // ramenées à 2.
    assert!(
        matches!(&q.project[1], CExpr::Round(RoundOp::Mul { drop: 4, to: 2 }, ..)),
        "{:?}",
        q.project[1]
    );
    let shift = |expr: &str| {
        let p = ok(&view(expr));
        match &p.views[p.view("v").unwrap()].query.project[1] {
            CExpr::Round(RoundOp::Div { shift, to }, ..) => (*shift, *to),
            other => panic!("{expr}: {other:?}"),
        }
    };
    // `a * 10^shift / b` : l'échelle voulue, plus celle du diviseur, moins
    // celle du dividende.
    assert_eq!(shift("round(i.price / i.rate, 2)"), (4, 2));
    assert_eq!(shift("round(i.price / :n, 2)"), (0, 2));
    assert_eq!(shift("round(:n / i.qty, 3)"), (3, 3));
    assert_eq!(shift("round(i.big / :n, 0)"), (-9, 0));
    assert_eq!(shift("round(i.price / i.big, 9)"), (16, 9));
    let unary = |expr: &str| {
        let p = ok(&view(expr));
        match &p.views[p.view("v").unwrap()].query.project[1] {
            CExpr::Unary(op, _) => Some(*op),
            _ => None,
        }
    };
    assert_eq!(unary("round(i.price, 4)"), Some(UnOp::Scale(2)));
    assert_eq!(unary("round(i.rate, 2)"), Some(UnOp::Round { drop: 2, to: 2 }));
    assert_eq!(unary("round(i.price, 0)"), Some(UnOp::Round { drop: 2, to: 0 }));
    assert_eq!(unary("round(i.price, 2)"), None);
    // Un littéral est mis à l'échelle à la compilation.
    let p = ok(&view("i.price + 0.5"));
    let CExpr::Arith(_, _, b) = &p.views[p.view("v").unwrap()].query.project[1] else {
        panic!()
    };
    assert_eq!(**b, CExpr::Decimal(50, 2));
    let p = ok(&view("i.price + 3"));
    let CExpr::Arith(_, _, b) = &p.views[p.view("v").unwrap()].query.project[1] else {
        panic!()
    };
    assert_eq!(**b, CExpr::Decimal(300, 2));
}

#[test]
fn a_range_on_a_decimal_column_is_bounded_by_its_index() {
    let src = "view v(lo decimal(2), hi decimal(2)) as select i.id, i.price from items i
        where i.owner = session.user_id and i.price between :lo and :hi order by i.price, i.id page 20;
        policy v: authenticated;";
    let p = ok(src);
    let q = &p.views[p.view("v").unwrap()].query;
    let Access::Range { lo, hi, eq, .. } = &q.steps[0].access else {
        panic!("{:?}", q.steps[0].access)
    };
    assert_eq!(eq.len(), 1);
    assert!(matches!(lo, Some((CExpr::Param(0), true))), "{lo:?}");
    assert!(matches!(hi, Some((CExpr::Param(1), true))), "{hi:?}");
    let shown = plan(src);
    assert!(shown.contains("price >= :lo and price <= :hi"), "{shown}");
    assert!(shown.contains("cursor on the index key"), "{shown}");
    // L'index déduit porte la colonne décimale, comme il porterait un `int`.
    let t = &p.schema.tables[p.schema.table("items").unwrap()];
    assert!(
        t.indexes
            .iter()
            .any(|ix| ix.cols.len() == 2 && ix.cols[1].ty == ColType::Decimal(2)),
        "{:?}",
        t.indexes
    );
    // Une borne littérale ou un `int` promu bornent de même ; le plan écrit
    // le littéral avec sa virgule.
    let shown = plan(
        "view v(n int) as select i.id from items i
        where i.owner = session.user_id and i.price >= 9.5 and i.price < :n order by i.price, i.id limit 20;
        policy v: authenticated;",
    );
    assert!(shown.contains("price >= 9.50 and price < :n"), "{shown}");
    // Une clé d'unicité sur un décimal.
    ok("table rates (id id primary key, owner id not null references auth_user(id) on delete cascade, rate decimal(4) not null, unique (owner, rate));
        view v(r decimal(4)) as select x.id from rates x where x.owner = session.user_id and x.rate = :r limit 1;
        policy v: authenticated;");
}

#[test]
fn writes_take_the_same_scale_or_an_int() {
    for stmt in [
        "update items set price = :p where id = :id;",
        "update items set price = :n where id = :id;",
        "update items set price = 9.5 where id = :id;",
        "update items set price = 3 where id = :id;",
        "update items set price = -0.01 where id = :id;",
        "update items set price = price + :p where id = :id;",
        "update items set price = price * 2 where id = :id;",
        "update items set price = price * :n - 1 where id = :id;",
        "update items set price = round(price * :r, 2) where id = :id;",
        "update items set price = round(:r, 2), rate = round(:p, 4) where id = :id;",
        "update items set price = round(price / :n, 2) where id = :id;",
        "update items set qty = round(:p, 0) where id = :id;",
        "update items set opt = null where id = :id;",
        "update items set opt = coalesce(opt, 0) + :p where id = :id;",
        "insert into items (owner, name, price, rate) values (session.user_id, 'x', :p, :r);",
        "insert into items (owner, name, price, rate, opt) values (session.user_id, 'x', :n, 0.5, 1);",
        "insert into items (owner, name, price) select i.owner, i.name, i.price * 2 from items i where i.id = :id;",
        "check :p >= 0 else 'negative'; check :r between 0 and 1 else 'bad_rate'; check :p <> 0.5 else 'half';",
        "check round(:p * :r, 2) <= 100 else 'too_much';",
        "let total = select sum(i.price) from items i where i.owner = session.user_id; check :total < 1000 else 'full';",
    ] {
        ok(&action(stmt));
    }
    // Un `int` écrit dans une colonne décimale est promu : `:n` vaut `:n.00`.
    let p = ok(&action("update items set price = :n where id = :id;"));
    let text = format!("{:?}", p.actions[p.action("a").unwrap()].stmts);
    assert!(text.contains("Unary(Scale(2), Param(3))"), "{text}");

    // Refusés : jamais de conversion qui perd des chiffres.
    for (stmt, needle, fix) in [
        (
            "update items set price = :r where id = :id;",
            "value for column `items.price`: expected `decimal(2)`, found `decimal(4)`",
            "`round(<value>, 2)`",
        ),
        (
            "update items set rate = :p where id = :id;",
            "expected `decimal(4)`, found `decimal(2)`",
            "`round(<value>, 4)`",
        ),
        (
            "update items set price = price * :r where id = :id;",
            "expected `decimal(2)`, found `decimal(6)`",
            "`round(<value>, 2)`",
        ),
        (
            "update items set qty = :p where id = :id;",
            "value for column `items.qty`: expected `int`, found `decimal(2)`",
            "`round(<value>, 0)`",
        ),
        (
            "update items set price = 9.999 where id = :id;",
            "`9.999` has 3 digits after the point, but a `decimal(2)` is expected",
            "at most 2 digit(s)",
        ),
        (
            "update items set price = 'x' where id = :id;",
            "expected `decimal(2)`, found `text`",
            "types never convert",
        ),
        (
            "update items set name = :p where id = :id;",
            "expected `text`, found `decimal(2)`",
            "types never convert",
        ),
        (
            "insert into items (owner, name, price) values (session.user_id, 'x', :r);",
            "expected `decimal(2)`, found `decimal(4)`",
            "round",
        ),
        (
            "insert into items (owner, name, price) select i.owner, i.name, i.rate from items i where i.id = :id;",
            "expected `decimal(2)`, found `decimal(4)`",
            "round",
        ),
        (
            "update items set big = 9223372037.5 where id = :id;",
            "`9223372037.5` does not fit in a `decimal(9)`",
            "64 bits",
        ),
        (
            "update items set big = 9223372037 where id = :id;",
            "9223372037 does not fit in a `decimal(9)`",
            "64 bits",
        ),
    ] {
        let e = one_error(&action(stmt));
        assert_eq!(e.code, "E0205", "{stmt}: {e:?}");
        assert!(e.message.contains(needle), "{stmt}: {}", e.message);
        assert!(e.fix.contains(fix), "{stmt}: {}", e.fix);
    }
}

#[test]
fn refused_expressions_name_round() {
    // (expression, extrait du message, extrait de la correction)
    for (expr, needle, fix) in [
        // Échelles différentes.
        (
            "i.price + i.rate",
            "`+` to `decimal(2)` and `decimal(4)`: the scales differ",
            "`round(<the decimal(2) value>, 4)`",
        ),
        (
            "i.rate - :p",
            "`-` to `decimal(4)` and `decimal(2)`",
            "`round(<the decimal(2) value>, 4)`",
        ),
        (
            "i.price + 0.005",
            "`0.005` has 3 digits after the point, but a `decimal(2)` is expected",
            "`round(<the decimal(2) value>, 3)` is exact",
        ),
        (
            "0.005 + i.price",
            "`0.005` has 3 digits",
            "`round(<the decimal(2) value>, 3)` is exact",
        ),
        // Produit de plus de 9 décimales.
        (
            "i.rate * i.big",
            "`decimal(4) * decimal(9)` would have 13 digits",
            "`round(<value>, s)`",
        ),
        ("i.big * 0.5", "would have 10 digits", "round"),
        // Division nue, modulo.
        (
            "i.price / 2",
            "cannot apply `/` to `decimal(2)` and `int`",
            "`round(a / b, s)`",
        ),
        (
            "2 / i.price",
            "cannot apply `/` to `int` and `decimal(2)`",
            "`round(a / b, s)`",
        ),
        (
            "i.price / i.rate",
            "`/` to `decimal(2)` and `decimal(4)`",
            "`round(a / b, s)`",
        ),
        ("1.5 / 2", "`/` to `decimal(1)` and `int`", "`round(a / b, s)`"),
        (
            "i.price % 2",
            "cannot apply `%` to `decimal(2)` and `int`",
            "two `int` values only",
        ),
        (
            "round(i.price / 2, 2) / 2",
            "`/` to `decimal(2)` and `int`",
            "`round(a / b, s)`",
        ),
        // `round` mal écrit.
        (
            "round(i.price, :n)",
            "second argument of `round` must be a literal whole number between 0 and 9",
            "`round(x, 2)`",
        ),
        ("round(i.price, 10)", "between 0 and 9", "`round(x, 2)`"),
        ("round(i.price, -1)", "between 0 and 9", "`round(x, 2)`"),
        ("round(i.price, 1.5)", "between 0 and 9", "`round(x, 2)`"),
        (
            "round(i.name, 2)",
            "first argument of `round`: expected a decimal or an `int`, found `text`",
            "round(value, digits)",
        ),
        (
            "round(i.name / 2, 2)",
            "dividend of `round`: expected a decimal or an `int`, found `text`",
            "round(value, digits)",
        ),
        (
            "round(i.price / i.name, 2)",
            "divisor of `round`: expected a decimal or an `int`, found `text`",
            "round(value, digits)",
        ),
        ("round(null, 2)", "first argument of `round`", "round(value, digits)"),
        // Autres types.
        ("i.price + i.name", "`+` to `decimal(2)` and `text`", "decimals"),
        ("i.price * i.id", "`*` to `decimal(2)` and `id`", "an `id` names a row"),
        ("-i.name", "cannot negate `text`", "an `int` or a decimal"),
        (
            "coalesce(i.opt, i.rate)",
            "second argument of `coalesce`: expected `decimal(2)`, found `decimal(4)`",
            "`round(<value>, 2)`",
        ),
        ("coalesce(i.opt, 0.005)", "`0.005` has 3 digits", "at most 2"),
        (
            "coalesce(i.qty, i.price)",
            "expected `int`, found `decimal(2)`",
            "`round(<value>, 0)`",
        ),
        (
            "case when i.qty > 1 then i.price else i.rate end",
            "branches of `case` have different types: `decimal(2)` and `decimal(4)`",
            "decimal(2)",
        ),
        (
            "lpad(i.price, 8, ' ')",
            "first argument of `lpad`: expected `text` or `int`, found `decimal(2)`",
            "lpad",
        ),
        (
            "length(i.price)",
            "argument of `length`: expected `text`, found `decimal(2)`",
            "types never convert",
        ),
    ] {
        let e = one_error(&view(expr));
        assert_eq!(e.code, "E0205", "{expr}: {e:?}");
        assert!(e.message.contains(needle), "{expr}: {}", e.message);
        assert!(e.fix.contains(fix), "{expr}: {}", e.fix);
    }
    // Comparaisons.
    for (cond, needle, fix) in [
        (
            "i.price = i.rate",
            "cannot compare `decimal(2)` with `decimal(4)`",
            "`round(<the decimal(2) value>, 4)`",
        ),
        (
            "i.rate > :p",
            "cannot compare `decimal(4)` with `decimal(2)`",
            "`round(<the decimal(2) value>, 4)`",
        ),
        (
            "i.price between :r and :p",
            "cannot compare `decimal(2)` with `decimal(4)`",
            "round",
        ),
        (
            "i.price = 9.999",
            "`9.999` has 3 digits",
            "`round(<the decimal(2) value>, 3)`",
        ),
        ("i.price in (1, 2.555)", "`2.555` has 3 digits", "at most 2"),
        (
            "i.price in (1, 'x')",
            "value in `in (...)`: expected `decimal(2)`, found `text`",
            "types never convert",
        ),
        ("i.price = 'x'", "cannot compare `decimal(2)` with `text`", "same type"),
        (
            "i.price = i.name",
            "cannot compare `decimal(2)` with `text`",
            "same type",
        ),
        ("i.price = true", "cannot compare `decimal(2)` with `bool`", "same type"),
        ("i.price", "must be a boolean, found `decimal(2)`", "condition"),
    ] {
        let e = one_error(&filter(cond));
        assert_eq!(e.code, "E0205", "{cond}: {e:?}");
        assert!(e.message.contains(needle), "{cond}: {}", e.message);
        assert!(e.fix.contains(fix), "{cond}: {}", e.fix);
    }
    // Nombre d'arguments : E0204.
    for expr in ["round(i.price)", "round(i.price, 2, 3)", "round()"] {
        let e = one_error(&view(expr));
        assert_eq!(e.code, "E0204", "{expr}: {e:?}");
        assert!(e.fix.contains("round(value, digits)"), "{}", e.fix);
    }
    // `round` est un nom pris.
    let e = one_error("function round(x int) as :x + 1;");
    assert_eq!(e.code, "E0207", "{e:?}");
}

#[test]
fn types_and_literals_that_are_not_decimals() {
    // (source, code, extrait de la correction)
    for (src, code, fix) in [
        ("table t (id id primary key, x decimal);", "E0208", "`decimal(2)`"),
        ("table t (id id primary key, x decimal(0));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(10));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(-2));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal());", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(n));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(2.0));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(10, 2));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(8, 2));", "E0101", "no precision"),
        (
            "table t (id id primary key, x numeric(10, 2));",
            "E0110",
            "`decimal(s)`",
        ),
        ("table t (id id primary key, x float(8));", "E0110", "`decimal(s)`"),
        ("table t (id id primary key, x numeric);", "E0208", "`decimal(s)`"),
        ("table t (id id primary key, x float);", "E0208", "`decimal(s)`"),
        (
            "table t (id id primary key, x double default 1.5);",
            "E0208",
            "`decimal(s)`",
        ),
        ("table t (id id primary key, x money);", "E0208", "`decimal(s)`"),
        ("enum decimal ('a', 'b');", "E0207", "another enum name"),
        // Défauts.
        (
            "table t (id id primary key, x decimal(2) default 9.999);",
            "E0205",
            "at most 2",
        ),
        (
            "table t (id id primary key, x decimal(2) default 'x');",
            "E0215",
            "`decimal(2)` literal",
        ),
        (
            "table t (id id primary key, x decimal(2) default now());",
            "E0215",
            "literal",
        ),
        (
            "table t (id id primary key, x int default 1.5);",
            "E0215",
            "`int` literal",
        ),
        (
            "table t (id id primary key, x text default 1.5);",
            "E0215",
            "`text` literal",
        ),
        (
            "view w(p decimal(2) = 1.234) as select i.id from items i where i.owner = session.user_id and i.price = :p limit 1; policy w: authenticated;",
            "E0205",
            "at most 2",
        ),
        (
            "view w(n int = 1.5) as select i.id from items i where i.owner = session.user_id and i.qty = :n limit 1; policy w: authenticated;",
            "E0215",
            "`int` literal",
        ),
        // Littéraux.
        (&view("i.price + 3."), "E0105", "`3.0`"),
        (&view("i.price + .5"), "E0105", "`0.5`"),
        (&view("i.price - .25"), "E0105", "`0.25`"),
        (&view("i.price + 1e3"), "E0110", "no exponent"),
        (&view("i.price + 1.5e3"), "E0110", "no exponent"),
        (&view("i.price * 1.5E-3"), "E0110", "no exponent"),
        (&view("i.big + 1.2345678901"), "E0101", "at most 9 digits"),
        (&view("i.price + 99999999999999999999.5"), "E0101", "fewer digits"),
        (&view("i.price + 92233720368547758.08"), "E0101", "fewer digits"),
        (&view("i.price - 92233720368547758.09"), "E0101", "fewer digits"),
        (&view("i.price + 1,5"), "E0206", "as"),
        (&view("i.qty + 1.5.2"), "E0101", ""),
    ] {
        let res = check(&app(src));
        let codes: Vec<&str> = res.errors.iter().map(|e| e.code).collect();
        assert_eq!(codes.first(), Some(&code), "{src}\n{:#?}", res.errors);
        let e = &res.errors[0];
        assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
        assert!(e.fix.contains(fix), "{src}: {}", e.fix);
    }
    // Un paramètre décimal a un défaut littéral, mis à son échelle.
    let p = ok(
        "view w(lo decimal(2) = 0, hi decimal(4) = 12.5, none decimal(2) = null) as select i.id from items i where i.owner = session.user_id and i.price >= :lo and i.rate <= :hi and (:none is null or i.price = :none) limit 1; policy w: authenticated;",
    );
    let params = &p.views[p.view("w").unwrap()].params;
    assert_eq!(
        (params[0].ty, &params[0].default, params[0].required),
        (ColType::Decimal(2), &Value::Int(0), false)
    );
    assert_eq!(
        (params[1].ty, &params[1].default),
        (ColType::Decimal(4), &Value::Int(125_000))
    );
    assert!(params[2].nullable);
}

#[test]
fn pages_and_templates_read_decimals() {
    let src = "view list(lo decimal(2) = 0) as select i.id, i.name, i.price, i.opt from items i where i.owner = session.user_id and i.price >= :lo order by i.price, i.id page 10;
        policy list: authenticated;
        action add(name text, price decimal(2), rate decimal(4) = 0.2) as begin insert into items (owner, name, price, rate) values (session.user_id, :name, :price, :rate); end;
        policy add: authenticated;
        page \"/\" (lo decimal(2) = 0, cursor text = null) load items = list(lo => :lo, cursor => :cursor) render \"home.html\";
        page \"/cheap\" () load items = list(lo => 9.5) render \"home.html\";
        page \"/from/{lo}\" (lo decimal(2)) load items = list(lo => :lo) render \"home.html\";";
    let with_home = |source: &str, home: &str| {
        let mut set = app(source);
        set.templates.push(("home.html".into(), home.into()));
        check(&set)
    };
    let form = "<form lingot-action=\"add\"><input name=\"name\"><input name=\"price\"><input name=\"rate\"></form>";
    for home in [
        "{{#each items.rows as i}}<p>{{i.name}} {{i.price}} {{i.opt}}</p>{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == 0}}free{{/if}}{{#if i.price != '9.99'}}x{{/if}}{{#if i.price == i.opt}}same{{/if}}{{#if i.opt}}set{{/if}}{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == '-0.5'}}x{{/if}}{{#if i.price == -3}}y{{/if}}{{/each}}",
    ] {
        let res = with_home(src, &format!("{home}{form}"));
        assert!(res.errors.is_empty(), "{home}\n{:#?}", res.errors);
    }
    // Un littéral qui n'est pas un décimal de cette échelle.
    for home in [
        "{{#each items.rows as i}}{{#if i.price == 'abc'}}x{{/if}}{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == '9.999'}}x{{/if}}{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == '1,5'}}x{{/if}}{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == true}}x{{/if}}{{/each}}",
        "{{#each items.rows as i}}{{#if i.price == i.name}}x{{/if}}{{/each}}",
    ] {
        let res = with_home(src, &format!("{home}{form}"));
        let codes: Vec<&str> = res.errors.iter().map(|e| e.code).collect();
        assert_eq!(codes, ["E0505"], "{home}\n{:#?}", res.errors);
        assert!(!res.errors[0].fix.is_empty());
    }
    // Un argument littéral de `load` suit l'échelle du paramètre.
    let res = with_home(&src.replace("list(lo => 9.5)", "list(lo => 9.555)"), form);
    assert_eq!(res.errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0205"]);
    // Un paramètre de page d'une autre échelle n'est pas celui de la vue.
    let res = with_home(&src.replace("(lo decimal(2))", "(lo decimal(4))"), form);
    assert!(!res.errors.is_empty(), "a page parameter of another scale");
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "{e:?}");
    }
}

#[test]
fn value_functions_take_and_return_decimals() {
    let p = ok(
        "function with_tax(price decimal(2), rate decimal(4)) as round(:price * (1 + :rate), 2);
         view v() as select i.id, with_tax(i.price, i.rate) as gross, with_tax(i.price, 0.2) as usual, with_tax(i.qty, 0) as whole
           from items i where i.owner = session.user_id order by i.id limit 10;
         policy v: authenticated;",
    );
    let out = &p.views[p.view("v").unwrap()].out;
    for f in &out[1..] {
        assert_eq!(f.ty, Ty::Scalar(D2), "{}", f.name);
    }
    let e = one_error(
        "function with_tax(price decimal(2), rate decimal(4)) as round(:price * (1 + :rate), 2);
         view v() as select i.id, with_tax(i.rate, i.rate) as gross from items i where i.owner = session.user_id order by i.id limit 10;
         policy v: authenticated;",
    );
    assert_eq!(e.code, "E0205", "{e:?}");
    assert!(e.message.contains("expected `decimal(2)`, found `decimal(4)`"), "{e:?}");
    assert!(e.fix.contains("`round(<value>, 2)`"), "{e:?}");
}

/// Rapport n° 26, B2 : un paramètre de page `int` passé à l'argument
/// `decimal(2)` d'un `load` est promu, comme un littéral ou un argument de
/// fonction ; une autre échelle reste refusée.
#[test]
fn a_page_int_is_promoted_to_a_decimal_argument() {
    let view = "view v(k int, p decimal(2)) as select i.id, i.price from items i where i.owner = session.user_id and i.qty = :k and i.price <= :p order by i.price, i.id page 10;
        policy v: authenticated;";
    let with_page = |page: &str| {
        let mut set = app(&format!("{view}\n{page}"));
        set.templates
            .push(("p.html".into(), "{{#each r.rows as i}}{{i.price}}{{/each}}".into()));
        check(&set)
    };
    let res = with_page("page \"/x/{p}\" (p int) load r = v(k => 1, p => :p) render \"p.html\";");
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(
        p.pages.iter().find(|x| x.path == "/x/{p}").unwrap().loads[0].args,
        [
            lingot_check::ir::ArgSrc::Const(Value::Int(1)),
            lingot_check::ir::ArgSrc::Scaled(0, 2)
        ]
    );
    // Un `int` nullable vers un paramètre requis : refusé pour la nullité,
    // comme avant, pas pour le type.
    let res = with_page("page \"/y\" (n int = null) load r = v(k => 1, p => :n) render \"p.html\";");
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].message.contains("may be null"), "{:#?}", res.errors);
    // Une autre échelle, ou un décimal vers un `int` : toujours refusé.
    for page in [
        "page \"/x/{p}\" (p decimal(4)) load r = v(k => 1, p => :p) render \"p.html\";",
        "page \"/x/{p}\" (p decimal(2)) load r = v(k => :p, p => :p) render \"p.html\";",
    ] {
        let res = with_page(page);
        assert_eq!(res.errors.len(), 1, "{page}\n{:#?}", res.errors);
        let e = &res.errors[0];
        assert_eq!(e.code, "E0205", "{e:?}");
        assert!(e.message.contains("expects"), "{e:?}");
    }
}

/// Rapport n° 26, B3 : `decimal` est réservé, comme `round`, pour une
/// fonction et un prédicat.
#[test]
fn decimal_is_not_a_function_name() {
    for src in [
        "function decimal(c int) as :c + 1;",
        "predicate decimal(c int) as :c > 1;",
        "function round(c int) as :c + 1;",
    ] {
        let e = one_error(src);
        assert_eq!(e.code, "E0207", "{src}: {e:?}");
        assert!(e.fix.contains("another"), "{src}: {e:?}");
    }
    let e = one_error("function decimal(c int) as :c + 1;");
    assert!(e.message.contains("`decimal` is reserved"), "{e:?}");
}

/// Rapport n° 26, B5 : deux échelles qui se suivent. Le `fix` garde la
/// valeur : l'autre littéral réécrit à la plus grande échelle, ou `round`
/// de l'autre côté ; il ne propose moins de décimales qu'en disant que la
/// valeur change.
#[test]
fn a_finer_literal_gets_a_fix_that_keeps_its_value() {
    for (expr, fix) in [
        ("1.5 + 1.25", "write `1.50` instead of `1.5`"),
        ("1.5 - 1.25", "write `1.50` instead of `1.5`"),
        ("-1.5 + 0.001", "write `-1.500` instead of `-1.5`"),
        ("1.5 < 1.25", "write `1.50` instead of `1.5`"),
        ("1.5 between 1.25 and 2", "write `1.50` instead of `1.5`"),
        ("i.price + 0.005", "`round(<the decimal(2) value>, 3)` is exact"),
        ("0.005 + i.price", "`round(<the decimal(2) value>, 3)` is exact"),
        ("i.price < 0.005", "`round(<the decimal(2) value>, 3)` is exact"),
    ] {
        let e = one_error(&view(expr));
        assert_eq!(e.code, "E0205", "{expr}: {e:?}");
        assert!(e.fix.contains(fix), "{expr}: {}", e.fix);
        assert!(!e.fix.contains("write at most"), "{expr}: {}", e.fix);
    }
    // Une colonne impose son échelle : la valeur arrondie est proposée, en
    // disant qu'elle change ; la forme exacte aussi.
    let e = one_error(&action("update items set price = 1.255 where id = :id;"));
    assert_eq!(e.code, "E0205", "{e:?}");
    assert!(
        e.message
            .contains("`1.255` has 3 digits after the point, but a `decimal(2)` is expected"),
        "{e:?}"
    );
    assert!(
        e.fix
            .contains("write `1.26` only if that rounded value is what you mean"),
        "{}",
        e.fix
    );
    assert!(e.fix.contains("to keep `1.255` exactly"), "{}", e.fix);
    let e = one_error(&action("update items set price = -1.255 where id = :id;"));
    assert!(e.fix.contains("write `-1.26` only if"), "{}", e.fix);
}

/// Rapport n° 26, B6 : dans un gabarit, un nombre entier hors de l'échelle
/// d'un décimal « ne tient pas » ; ce n'est pas un autre type.
#[test]
fn a_template_int_too_large_for_the_scale_does_not_fit() {
    let src = "view list() as select i.id, i.price from items i where i.owner = session.user_id order by i.price, i.id page 10;
        policy list: authenticated;
        page \"/\" () load items = list() render \"home.html\";";
    for (n, ok) in [
        ("92233720368547758", true),
        ("-92233720368547758", true),
        ("92233720368547759", false),
        ("-92233720368547759", false),
        ("9223372036854775807", false),
    ] {
        let mut set = app(src);
        set.templates.push((
            "home.html".into(),
            format!("{{{{#each items.rows as a}}}}{{{{#if a.price == {n}}}}}x{{{{/if}}}}{{{{/each}}}}"),
        ));
        let res = check(&set);
        if ok {
            assert!(res.errors.is_empty(), "{n}\n{:#?}", res.errors);
            continue;
        }
        assert_eq!(res.errors.len(), 1, "{n}\n{:#?}", res.errors);
        let e = &res.errors[0];
        assert_eq!(e.code, "E0505", "{n}: {e:?}");
        assert_eq!(e.message, format!("{n} does not fit in a `decimal(2)`"), "{e:?}");
        assert!(e.fix.contains("64 bits"), "{e:?}");
    }
}
