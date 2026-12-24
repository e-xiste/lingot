//! Un test par construction du langage et un test par erreur de syntaxe.

use lingot_syntax::ast::*;
use lingot_syntax::template::{EscCtx, TExpr, TNode};
use lingot_syntax::{Diagnostic, parse_source, parse_template};

fn ok(src: &str) -> Vec<Decl> {
    let (d, errs) = parse_source(0, "t.lingot", src);
    assert!(errs.is_empty(), "{errs:#?}");
    d
}

fn err(src: &str) -> Diagnostic {
    let (_, errs) = parse_source(0, "t.lingot", src);
    assert!(!errs.is_empty(), "no error for: {src}");
    assert!(!errs[0].fix.is_empty(), "error without fix: {:?}", errs[0]);
    errs[0].clone()
}

fn terr(src: &str) -> Diagnostic {
    let (_, errs) = parse_template(0, "t.html", src);
    assert!(!errs.is_empty(), "no error for: {src}");
    assert!(!errs[0].fix.is_empty());
    errs[0].clone()
}

#[test]
fn enum_decl() {
    let d = ok("enum priority ('low', 'normal', 'high');");
    let Decl::Enum(e) = &d[0] else { panic!() };
    assert_eq!(e.name.name, "priority");
    assert_eq!(
        e.values.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        ["low", "normal", "high"]
    );
}

#[test]
fn table_decl() {
    let d = ok("table tasks (
        id id primary key,
        list_id id not null references lists(id) on delete cascade,
        title text not null,
        done bool not null default false,
        due date,
        created_at timestamp not null default now(),
        owner id default session.user_id references auth_user(id) on delete restrict,
        unique (list_id, title)
    );");
    let Decl::Table(t) = &d[0] else { panic!() };
    assert_eq!(t.columns.len(), 7);
    assert!(t.columns[0].primary_key);
    let r = t.columns[1].references.as_ref().unwrap();
    assert!(r.cascade && r.table.name == "lists");
    assert_eq!(t.columns[3].default.as_ref().unwrap().kind, ExprKind::Bool(false));
    assert!(!t.columns[6].references.as_ref().unwrap().cascade);
    assert_eq!(t.uniques[0].columns.len(), 2);
}

#[test]
fn keywords_are_case_insensitive() {
    ok("TABLE t (id id PRIMARY KEY, n text NOT NULL);");
    ok("View v() As Select t.id From t t Where t.id = 1 Limit 1;");
}

#[test]
fn predicate_decl() {
    let d = ok("predicate can_read(list_id id) as
        exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id);");
    let Decl::Predicate(p) = &d[0] else { panic!() };
    assert_eq!(p.params[0].name.name, "list_id");
    assert!(matches!(p.body.kind, ExprKind::Exists { negated: false, .. }));
}

#[test]
fn view_decl_paged() {
    let d = ok("view list_tasks(list_id id, done bool = null) as
        select t.id, t.title, lower(t.title) as low,
               array(select g.id from tags g where g.task_id = t.id order by g.id limit 5) as tags
        from tasks t
        join lists l on l.id = t.list_id
        left join notes n on n.task_id = t.id
        where t.list_id = :list_id and (:done is null or t.done = :done)
          and t.due between :a and :b and t.priority in ('low', 'high')
          and not exists (select 1 from x y where y.id = t.id)
        order by t.due desc nulls last, t.id
        page 50;");
    let Decl::View(v) = &d[0] else { panic!() };
    assert_eq!(v.page.unwrap().0, 50);
    assert!(!v.returns_one);
    assert_eq!(v.select.items.len(), 4);
    assert!(matches!(v.select.items[3].expr.kind, ExprKind::Array(_)));
    assert_eq!(v.select.joins.len(), 2);
    assert!(v.select.joins[1].left);
    assert!(v.select.order_by[0].desc);
    assert_eq!(v.select.order_by[0].nulls_first, Some(false));
    assert_eq!(v.params[1].default.as_ref().unwrap().kind, ExprKind::Null);
}

#[test]
fn view_returns_one_and_aggregates() {
    let d = ok("view one(id id) returns one as select t.id from tasks t where t.id = :id;");
    let Decl::View(v) = &d[0] else { panic!() };
    assert!(v.returns_one);
    let d = ok("view counts() as
        select l.id, count(*) as n, count(t.id) filter (where t.done = false) as open_count,
               sum(t.points) as s, min(t.due) as a, max(t.due) as b
        from lists l left join tasks t on t.list_id = l.id
        where l.owner = session.user_id group by l.id order by l.id limit 10;");
    let Decl::View(v) = &d[0] else { panic!() };
    let ExprKind::Call { name, star, .. } = &v.select.items[1].expr.kind else {
        panic!()
    };
    assert!(name == "count" && *star);
    let ExprKind::Call { filter, .. } = &v.select.items[2].expr.kind else {
        panic!()
    };
    assert!(filter.is_some());
    assert_eq!(v.select.group_by.len(), 1);
    assert_eq!(v.select.limit.unwrap().0, 10);
}

#[test]
fn action_decl() {
    let d = ok(
        "action create_task(list_id id, title text, due date = null, priority priority = 'normal') as
    begin
      check length(:title) between 1 and 200 else 'title_length';
      let task_id = insert into tasks (list_id, title) values (:list_id, :title) returning id;
      insert into log (task_id) select t.id from tasks t where t.id = :task_id on conflict do nothing;
      update tasks set title = :title, due = :due where id = :task_id;
      delete from tasks where id = :task_id and done <> true;
      return :task_id as id;
    end;",
    );
    let Decl::Action(a) = &d[0] else { panic!() };
    assert_eq!(a.body.len(), 6);
    assert!(matches!(&a.body[0], Stmt::Check { code, .. } if code == "title_length"));
    let Stmt::Insert(i) = &a.body[1] else { panic!() };
    assert_eq!(i.let_name.as_ref().unwrap().name, "task_id");
    let Stmt::Insert(i) = &a.body[2] else { panic!() };
    assert!(i.on_conflict_nothing && matches!(i.source, InsertSource::Select(_)));
    assert!(matches!(&a.body[3], Stmt::Update { sets, .. } if sets.len() == 2));
    assert!(matches!(&a.body[4], Stmt::Delete { .. }));
    assert!(matches!(&a.body[5], Stmt::Return { items, .. } if items.len() == 1));
}

#[test]
fn policy_decl() {
    let d = ok("policy a: public; policy b: authenticated; policy c: can_read(:list_id);");
    assert!(matches!(&d[0], Decl::Policy(p) if p.rule == PolicyRule::Public));
    assert!(matches!(&d[1], Decl::Policy(p) if p.rule == PolicyRule::Authenticated));
    assert!(matches!(&d[2], Decl::Policy(p) if matches!(p.rule, PolicyRule::Expr(_))));
}

/// `unscoped (t1, t2)` suit la règle, quelle qu'elle soit.
#[test]
fn policy_unscoped() {
    let d = ok(
        "policy a: public unscoped (stock); policy b: authenticated unscoped (stock, counters);
         policy c: can_read(:list_id) or is_admin() unscoped (stock); policy d: operator unscoped (stock);
         policy e: public;",
    );
    let names = |i: usize| match &d[i] {
        Decl::Policy(p) => p.unscoped.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
        _ => panic!(),
    };
    assert!(matches!(&d[0], Decl::Policy(p) if p.rule == PolicyRule::Public));
    assert_eq!(names(0), ["stock"]);
    assert!(matches!(&d[1], Decl::Policy(p) if p.rule == PolicyRule::Authenticated));
    assert_eq!(names(1), ["stock", "counters"]);
    assert!(matches!(&d[2], Decl::Policy(p) if matches!(p.rule, PolicyRule::Expr(_))));
    assert_eq!(names(2), ["stock"]);
    assert!(matches!(&d[3], Decl::Policy(p) if p.rule == PolicyRule::Operator));
    assert!(names(4).is_empty());
}

#[test]
fn page_decl() {
    let d = ok("page \"/lists/{list_id}\" (list_id id, done bool = null)
        authenticated
        load list = list_detail(list_id => :list_id)
        load tasks = list_tasks(list_id => :list_id, done => :done)
        render \"list.html\" layout \"base.html\";
      page \"/login\" () render \"login.html\";");
    let Decl::Page(p) = &d[0] else { panic!() };
    assert!(p.authenticated);
    assert_eq!(p.loads.len(), 2);
    assert_eq!(p.loads[1].args.len(), 2);
    assert_eq!(p.layout.as_ref().unwrap().0, "base.html");
    let Decl::Page(p) = &d[1] else { panic!() };
    assert!(p.layout.is_none() && p.loads.is_empty());
}

#[test]
fn expose_decl() {
    let d = ok("expose view v as get \"/api/v\"; expose action a as post \"/api/a/{id}\" status 201;");
    assert!(matches!(&d[0], Decl::Expose(e) if e.is_view && !e.method_post && e.status.is_none()));
    assert!(matches!(&d[1], Decl::Expose(e) if !e.is_view && e.method_post && e.status == Some(201)));
}

#[test]
fn comments_and_strings() {
    let d = ok("-- commentaire\nenum e ('l''été'); -- fin");
    let Decl::Enum(e) = &d[0] else { panic!() };
    assert_eq!(e.values[0].0, "l'été");
}

#[test]
fn positions_are_reported() {
    let e = err("enum e ('a');\n\n  view v( as select;");
    assert_eq!((e.line, e.file.as_str()), (3, "t.lingot"));
    assert_eq!(e.column, 11);
}

#[test]
fn recovery_reports_several_errors() {
    let (d, errs) = parse_source(0, "t.lingot", "enum a 'x'; enum b ('y'); table t (id); enum c ('z');");
    assert_eq!(errs.len(), 2);
    assert_eq!(d.len(), 2);
}

// ---- Erreurs E01xx ----

#[test]
fn e0101_unexpected_token() {
    let e = err("enum e 'a';");
    assert_eq!(e.code, "E0101");
    let e = err("view v() as select t.id from t where t.id = 1 limit 1;");
    assert!(e.code == "E0101" && e.fix.contains("alias"), "{e:?}");
    let e = err("view v() as select t.id from t t where t.id != 1 limit 1;");
    assert!(e.code == "E0101" && e.fix.contains("<>"));
    let e = err("view v() as select t.id x from t t limit 1;");
    assert!(e.code == "E0101" && e.fix.contains("`as`"));
    // Sans `where`, l'instruction s'analyse (action `operator`) ; c'est la
    // vérification qui la refuse ailleurs. Autre chose qu'un `where` reste
    // une erreur de syntaxe.
    let e = err("action a() as begin update t set x = 1 end;");
    assert!(e.code == "E0101" && e.fix.contains("where"));
    let e = err("action a() as begin delete from t end;");
    assert!(e.code == "E0101" && e.fix.contains("where"));
    let e = err("table t (id id primary key, x id references u(id));");
    assert!(e.code == "E0101" && e.fix.contains("on delete"));
    let e = err("page \"/x\" () load a = v(:id) render \"x.html\";");
    assert!(e.code == "E0101" && e.fix.contains("named"));
    let e = err("view v() as select t.id from t t where t.name = \"x\" limit 1;");
    assert!(e.code == "E0101" && e.fix.contains("'x'"));
    let e = err("view order() as select t.id from t t limit 1;");
    assert!(e.code == "E0101" && e.message.contains("reserved"));
    let e = err("select 1;");
    assert!(e.code == "E0101" && e.fix.contains("view"));
}

#[test]
fn e0102_create() {
    let e = err("create table t (id id primary key);");
    assert!(e.code == "E0102" && e.fix.contains("remove `create`"));
    let e = err("create index i on t (a);");
    assert!(e.code == "E0102" && e.fix.contains("deduced"));
}

#[test]
fn e0103_uppercase_identifier() {
    let e = err("table Tasks (id id primary key);");
    assert!(e.code == "E0103" && e.fix.contains("`tasks`"));
    let e = err("view v(a id) as select t.id from t t where t.id = :A limit 1;");
    assert_eq!(e.code, "E0103");
}

#[test]
fn e0105_lexical() {
    assert_eq!(err("enum e ('a);").code, "E0105");
    assert_eq!(err("enum é ('a');").code, "E0105");
}

#[test]
fn e0110_out_of_subset() {
    let cases = [
        ("view v() as select distinct t.id from t t limit 1;", "group by"),
        ("view v() as select * from t t limit 1;", "list the columns"),
        (
            "view v() as select t.id from t t union select u.id from u u;",
            "one view",
        ),
        (
            "view v() as select t.id from t t group by t.id having count(*) > 1 limit 1;",
            "where",
        ),
        ("with x as (select 1) select 1;", "predicate"),
        (
            "view v() as select t.id, row_number() over (order by t.id) as n from t t limit 1;",
            "group by",
        ),
        (
            "view v() as select t.id from t t where t.id in (select u.id from u u) limit 1;",
            "exists",
        ),
        ("view v() as select t.id, (select 1) as x from t t limit 1;", "exists"),
        (
            "view v() as select t.id from t t right join u u on u.id = t.id limit 1;",
            "left join",
        ),
        (
            "view v() as select t.id from t t join u u using (id) limit 1;",
            "on a.col",
        ),
        ("view v() as select t.id from t t limit 10 offset 5;", "page n"),
        (
            "view v() as select t.id from t t where t.at > now() - interval '1 month' limit 1;",
            "interval '<n> <unit>'",
        ),
        (
            "view v() as select t.id from t t where t.name like 'a%' limit 1;",
            "lower",
        ),
        (
            "view v() as select case t.a when 1 then 2 end as x from t t limit 1;",
            "case when",
        ),
        ("view v() as select t.id from t t, u u limit 1;", "join"),
        ("view v() as select t.id from (select 1) t limit 1;", "exists"),
        ("table t (id id primary key, name varchar(20));", "`text`"),
        ("table t (id id primary key, x int check (x > 0));", "actions"),
        ("table t (id id primary key, x float default 1.5e3);", "`int`"),
        ("action a() as begin select 1; end;", "check exists"),
        ("action a() as begin if true then end;", "check"),
        (
            "action a() as begin insert into t (a) values (1), (2); end;",
            "one `insert` per row",
        ),
        (
            "action a() as begin insert into t (a) values (1) on conflict do update set a = 2; end;",
            "do nothing",
        ),
        ("action a() as begin let x = (select 1 from t t); end;", "returning"),
        (
            "view v() as select count(distinct t.id) as n from t t limit 1;",
            "group by",
        ),
        ("view v() as select t.id::text as x from t t limit 1;", "compile time"),
    ];
    for (src, hint) in cases {
        let e = err(src);
        assert_eq!(e.code, "E0110", "{src} -> {e:?}");
        assert!(e.fix.contains(hint), "{src} -> fix {:?} lacks {hint:?}", e.fix);
    }
}

// ---- Arithmétique ----

/// Réécrit une expression avec toutes ses parenthèses.
fn shape(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Param(p) => format!(":{p}"),
        ExprKind::Column { name, .. } => name.clone(),
        ExprKind::Call { name, .. } => format!("{name}()"),
        ExprKind::Arith(op, a, b) => format!("({} {} {})", shape(a), op.symbol(), shape(b)),
        ExprKind::Neg(a) => format!("neg({})", shape(a)),
        ExprKind::Cmp(op, a, b) => format!("{} {} {}", shape(a), op.symbol(), shape(b)),
        ExprKind::Between(x, lo, hi) => format!("{} between {} and {}", shape(x), shape(lo), shape(hi)),
        other => format!("{other:?}"),
    }
}

fn selected(expr: &str) -> String {
    let d = ok(&format!("view v(n int) as select {expr} as x from t t limit 1;"));
    let Decl::View(v) = &d[0] else { panic!() };
    shape(&v.select.items[0].expr)
}

#[test]
fn arithmetic_precedence_and_associativity() {
    for (src, want) in [
        ("t.a + t.b * 2", "(a + (b * 2))"),
        ("t.a * t.b + 2", "((a * b) + 2)"),
        ("t.a - t.b - t.c", "((a - b) - c)"),
        ("t.a - t.b + t.c", "((a - b) + c)"),
        ("t.a * t.b * t.c", "((a * b) * c)"),
        ("(t.a + t.b) * 2", "((a + b) * 2)"),
        ("t.a - (t.b - t.c)", "(a - (b - c))"),
        ("today() - 7", "(today() - 7)"),
        // Le moins : binaire après une valeur, signe d'un littéral sinon.
        ("t.a - 5", "(a - 5)"),
        ("t.a -5", "(a - 5)"),
        ("t.a - -5", "(a - -5)"),
        ("-5 * t.a", "(-5 * a)"),
        ("-t.a * 2", "(neg(a) * 2)"),
        ("-(t.a + 1)", "neg((a + 1))"),
        ("- -t.a", "neg(neg(a))"),
        // L'arithmétique lie plus fort que les comparaisons.
        ("t.a + 1 > :n * 2", "(a + 1) > (:n * 2)"),
        ("t.a between :n - 1 and :n + 1", "a between (:n - 1) and (:n + 1)"),
    ] {
        assert_eq!(selected(src), want, "{src}");
    }
    // Partout où une expression est admise.
    ok("action a(n int) as begin
          check :n * 2 + 1 < 100 else 'too_big';
          insert into t (a, d) values (:n + 1, today() + 7);
          update t set a = a + :n, b = b * 2 where id = :n and d >= today() - 7;
          return :n - 1 as rest;
        end;");
    ok("view v() as select sum(l.qty * l.price) as total from l l where l.o = session.user_id limit 1;");
    ok("predicate late(d date) as :d < today() - 30;");
    ok("policy v: exists (select 1 from t x where x.o = session.user_id and x.d > today() - 1);");
}

#[test]
fn arithmetic_limits() {
    // Division et modulo s'analysent partout (seconde tranche).
    for src in [
        "view v() as select t.a / 2 as x from t t limit 1;",
        "view v() as select t.a * 2 % 3 as x from t t limit 1;",
        "view v() as select t.id from t t where t.a = 4 / 2 limit 1;",
        "action a() as begin update t set a = a / 2 where id = 1; end;",
    ] {
        ok(src);
    }
    // Une chaîne démesurée est refusée avant d'épuiser la pile.
    let e = err(&format!(
        "view v() as select t.a{} as x from t t limit 1;",
        " + 1".repeat(1200)
    ));
    assert_eq!(e.code, "E0106", "{e:?}");
    let e = err(&format!(
        "view v() as select {}t.a as x from t t limit 1;",
        "- ".repeat(40)
    ));
    assert_eq!(e.code, "E0106", "{e:?}");
    // Un défaut reste un littéral.
    let e = err("table t (id id primary key, d date default today() + 7);");
    assert_eq!(e.code, "E0101", "{e:?}");
}

// ---- Seconde tranche du calcul : division, modulo, durées, extract ----

#[test]
fn division_and_modulo_bind_like_multiplication() {
    for (src, want) in [
        ("t.a / 2", "(a / 2)"),
        ("t.a % 2", "(a % 2)"),
        ("t.a + t.b / 2", "(a + (b / 2))"),
        ("t.a - t.b % 2", "(a - (b % 2))"),
        ("t.a / t.b + 2", "((a / b) + 2)"),
        // Même priorité que `*`, de gauche à droite.
        ("t.a / t.b * t.c", "((a / b) * c)"),
        ("t.a * t.b / t.c", "((a * b) / c)"),
        ("t.a / t.b / t.c", "((a / b) / c)"),
        ("t.a % t.b % t.c", "((a % b) % c)"),
        ("t.a * t.b % t.c / 2", "(((a * b) % c) / 2)"),
        ("t.a / (t.b / t.c)", "(a / (b / c))"),
        ("(t.a + t.b) % 2", "((a + b) % 2)"),
        ("-t.a / 2", "(neg(a) / 2)"),
        ("t.a / -2", "(a / -2)"),
        ("t.a * :n / 100 > t.b % 15", "((a * :n) / 100) > (b % 15)"),
    ] {
        assert_eq!(selected(src), want, "{src}");
    }
    // Comptés dans le plafond d'opérateurs, comme `+`.
    let e = err(&format!(
        "view v() as select t.a{} as x from t t limit 1;",
        " / 1".repeat(1200)
    ));
    assert_eq!(e.code, "E0106", "{e:?}");
}

fn selected_expr(expr: &str) -> Expr {
    let d = ok(&format!("view v(n int) as select {expr} as x from t t limit 1;"));
    let Decl::View(v) = &d[0] else { panic!() };
    v.select.items[0].expr.clone()
}

#[test]
fn interval_literals() {
    const S: i64 = 1_000_000;
    for (text, micros) in [
        ("0 seconds", 0),
        ("1 second", S),
        ("30 seconds", 30 * S),
        ("1 minute", 60 * S),
        ("90 minutes", 5400 * S),
        ("1 hour", 3600 * S),
        ("24 hours", 86_400 * S),
        ("1 day", 86_400 * S),
        ("7 days", 7 * 86_400 * S),
        // Le pluriel ne dépend pas du nombre.
        ("1 days", 86_400 * S),
        ("2 hour", 7200 * S),
        ("007 minutes", 420 * S),
    ] {
        let e = selected_expr(&format!("interval '{text}'"));
        assert_eq!(
            e.kind,
            ExprKind::Interval {
                micros,
                text: text.to_string()
            },
            "{text}"
        );
    }
    // Toute autre forme est refusée, et le `fix` dit quoi écrire.
    for text in [
        "1 month",
        "1 year",
        "1 week",
        "1 hour 30 minutes",
        "1.5 hours",
        "-1 hour",
        "+1 hour",
        "hour",
        "1",
        "",
        "1hour",
        "1 Hour",
        "1 h",
        "1  hour",
        " 1 hour",
        "1 hour ",
        "one hour",
        "01:30:00",
        "106751992 days",
        "999999999999999999999 seconds",
    ] {
        let e = err(&format!(
            "view v() as select t.id from t t where t.at > now() - interval '{text}' limit 1;"
        ));
        assert_eq!(e.code, "E0110", "{text} -> {e:?}");
        assert!(e.message.contains(&format!("interval '{text}'")), "{e:?}");
        assert!(
            e.fix.contains("interval '<n> <unit>'") && e.fix.contains(":n * interval '1 minute'"),
            "{e:?}"
        );
        assert!(e.line == 1 && e.column > 1, "{e:?}");
    }
    // La plus longue durée qui tient dans 64 bits.
    selected_expr("interval '106751991 days'");
    // Dans un calcul : `interval` lie comme une valeur.
    let e = selected_expr("t.at + t.n * interval '1 minute'");
    let ExprKind::Arith(ArithOp::Add, _, r) = &e.kind else {
        panic!("{e:?}")
    };
    assert!(
        matches!(&r.kind, ExprKind::Arith(ArithOp::Mul, _, i) if matches!(i.kind, ExprKind::Interval { micros: 60_000_000, .. })),
        "{r:?}"
    );
    // Sans chaîne derrière, `interval` reste un nom ordinaire.
    ok("view v() as select t.interval from t t limit 1;");
}

#[test]
fn extract_and_date() {
    let e = selected_expr("extract(hour from t.at)");
    let ExprKind::Extract { field, expr } = &e.kind else {
        panic!("{e:?}")
    };
    assert_eq!(field.name, "hour");
    assert!(matches!(&expr.kind, ExprKind::Column { name, .. } if name == "at"));
    // L'argument est une expression entière ; `extract` est une valeur comme une autre.
    let e = selected_expr("extract(epoch from now() - t.at) / 60 % 15");
    let ExprKind::Arith(ArithOp::Mod, l, _) = &e.kind else {
        panic!("{e:?}")
    };
    let ExprKind::Arith(ArithOp::Div, x, _) = &l.kind else {
        panic!("{l:?}")
    };
    assert!(
        matches!(&x.kind, ExprKind::Extract { field, expr } if field.name == "epoch" && matches!(expr.kind, ExprKind::Arith(ArithOp::Sub, ..)))
    );
    // `date(...)` est un appel ordinaire.
    let e = selected_expr("date(t.at)");
    assert!(matches!(&e.kind, ExprKind::Call { name, args, .. } if name == "date" && args.len() == 1));
    ok("action a(at timestamp) as begin
          check extract(minute from :at) % 15 = 0 and extract(hour from :at) between 9 and 17 else 'slot';
          update t set day = date(:at), fin = :at + n * interval '1 minute' where id = 1;
        end;");
    // Formes fautives : la correction montre la forme attendue.
    for src in [
        "view v() as select extract(t.at) as x from t t limit 1;",
        "view v() as select extract(hour, t.at) as x from t t limit 1;",
        "view v() as select extract('hour' from t.at) as x from t t limit 1;",
        "view v() as select extract(hour from t.at as x from t t limit 1;",
    ] {
        let e = err(src);
        assert_eq!(e.code, "E0101", "{src} -> {e:?}");
    }
    let e = err("view v() as select extract(hour, t.at) as x from t t limit 1;");
    assert!(e.fix.contains("extract(<field> from <value>)"), "{e:?}");
}

// ---- Gabarits ----

#[test]
fn template_constructions() {
    let (t, errs) = parse_template(
        0,
        "t.html",
        "<h1 class=\"a {{x.cls}}\">{{ item.title }}</h1>
         {{#each rows.rows as r}}<a href=\"/r/{{r.id}}?q={{params.q}}\">{{r.name}}</a>{{else}}none{{/each}}
         {{#if a.b == 'x' and not (c or d != 3)}}yes{{else}}no{{/if}}
         {{> footer}}",
    );
    assert!(errs.is_empty(), "{errs:#?}");
    let outs: Vec<EscCtx> = flatten(&t.nodes)
        .into_iter()
        .filter_map(|n| {
            if let TNode::Out { ctx, .. } = n {
                Some(ctx)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        outs,
        [EscCtx::Attr, EscCtx::Text, EscCtx::Url, EscCtx::Url, EscCtx::Text]
    );
    let all = flatten(&t.nodes);
    assert!(
        all.iter()
            .any(|n| matches!(n, TNode::Each { var, els, .. } if var == "r" && !els.is_empty()))
    );
    assert!(all.iter().any(|n| matches!(
        n,
        TNode::If {
            cond: TExpr::And(..),
            ..
        }
    )));
    assert!(
        all.iter()
            .any(|n| matches!(n, TNode::Include { name, .. } if name == "footer"))
    );
}

fn flatten(nodes: &[TNode]) -> Vec<TNode> {
    let mut out = Vec::new();
    for n in nodes {
        out.push(n.clone());
        match n {
            TNode::If { then, els, .. } => {
                out.extend(flatten(then));
                out.extend(flatten(els));
            }
            TNode::Each { body, els, .. } => {
                out.extend(flatten(body));
                out.extend(flatten(els));
            }
            TNode::Form { attrs, then, .. } => {
                out.extend(flatten(attrs));
                if let Some(t) = then {
                    out.extend(flatten(t));
                }
            }
            _ => {}
        }
    }
    out
}

#[test]
fn template_forms() {
    let (t, errs) = parse_template(
        0,
        "t.html",
        "<form lingot-action=\"create_task\" lingot-then=\"/lists/{{list.id}}\" class=\"f\">
           <input type=\"hidden\" name=\"list_id\" value=\"{{list.id}}\">
           <input name=\"title\"><input type=\"checkbox\" name=\"done\">
           <select name=\"priority\"><option value=\"low\">L</option></select>
           <button>Go</button>
         </form><input name=\"outside\">",
    );
    assert!(errs.is_empty(), "{errs:#?}");
    assert_eq!(t.forms.len(), 1);
    let f = &t.forms[0];
    assert_eq!(f.action, "create_task");
    assert_eq!(
        f.fields.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        ["list_id", "title", "done", "priority"]
    );
    assert!(f.fields[2].checkbox);
    let TNode::Form { attrs, then, .. } = &t.nodes[0] else {
        panic!("{:?}", t.nodes[0])
    };
    assert_eq!(attrs, &[TNode::Text(" class=\"f\"".into())]);
    assert_eq!(then.as_ref().unwrap().len(), 2);
}

#[test]
fn e0120_template_syntax() {
    for src in [
        "{{#if a}}x",
        "{{/if}}",
        "{{#each a}}x{{/each}}",
        "{{#if a = 1}}x{{/if}}",
        "{{foo bar}}",
        "{{#if a}}x{{/each}}",
        "{{#unless a}}x{{/unless}}",
        "<a href=\"/x",
    ] {
        assert_eq!(terr(src).code, "E0120", "{src}");
    }
}

#[test]
fn e0501_forbidden_interpolation() {
    for src in [
        "<script>var a = 1;</script>",
        "<style>a { color: {{c}} }</style>",
        "<a onclick=\"go()\">x</a>",
        "<p style=\"color: {{c}}\">x</p>",
        "<p class={{c}}>x</p>",
        "<p {{attrs}}>x</p>",
        "{{{raw}}}",
        // Banc n° 2 (11 décembre 2026), changement délibéré :
        // `<input {{#if a}}checked{{/if}}>` était attendu ici en E0501 ; un
        // attribut booléen seul dans son `{{#if}}` est maintenant admis.
        // Restent refusées les formes voisines.
        "<p {{#if a}}checked{{/if}}>x</p>",
        "<input {{#if a}}checked{{else}}disabled{{/if}}>",
        "<input {{#if a}}value=\"1\"{{/if}}>",
        "<p class=\"{{#if a}}x{{/if}}\">x</p>",
        "<!-- {{x}} -->",
    ] {
        assert_eq!(terr(src).code, "E0501", "{src}");
    }
}

#[test]
fn e0502_url_must_be_local() {
    for src in [
        "<a href=\"{{url}}\">x</a>",
        "<a href=\"javascript:alert(1)\">x</a>",
        "<img src=\"//evil.test/{{x}}\">",
        "<a href=\"https://example.test/{{x}}\">x</a>",
        "<form lingot-action=\"a\" lingot-then=\"{{next}}\"></form>",
    ] {
        assert_eq!(terr(src).code, "E0502", "{src}");
    }
    let (_, errs) = parse_template(
        0,
        "t.html",
        "<a href=\"https://example.test/doc\">x</a><a href=\"?p={{x}}\">y</a><a href=\"#top\">z</a>",
    );
    assert!(errs.is_empty());
}

#[test]
fn e0503_e0507_forms() {
    assert_eq!(
        terr("<form lingot-action=\"a\"><input name=\"{{n}}\"></form>").code,
        "E0503"
    );
    assert_eq!(terr("<form method=\"post\" action=\"/x\"></form>").code, "E0507");
    assert_eq!(terr("<form lingot-action=\"a\" method=\"get\"></form>").code, "E0507");
    assert_eq!(terr("<div lingot-action=\"a\"></div>").code, "E0507");
    assert_eq!(terr("<form lingot-then=\"/x\"></form>").code, "E0507");
}

// ---- Troisième tranche : texte, lecture d'une valeur dans une action ----

/// Comme `shape`, avec `||`, les littéraux de texte et les arguments d'appel.
fn text_shape(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Str(s) => format!("'{s}'"),
        ExprKind::Concat(a, b) => format!("[{} || {}]", text_shape(a), text_shape(b)),
        ExprKind::Arith(op, a, b) => format!("({} {} {})", text_shape(a), op.symbol(), text_shape(b)),
        ExprKind::Cmp(op, a, b) => format!("{} {} {}", text_shape(a), op.symbol(), text_shape(b)),
        ExprKind::Between(x, lo, hi) => {
            format!("{} between {} and {}", text_shape(x), text_shape(lo), text_shape(hi))
        }
        ExprKind::And(a, b) => format!("{} and {}", text_shape(a), text_shape(b)),
        ExprKind::Call { name, args, .. } => {
            format!("{name}({})", args.iter().map(text_shape).collect::<Vec<_>>().join(", "))
        }
        _ => shape(e),
    }
}

#[test]
fn concatenation_binds_below_addition_and_above_comparisons() {
    for (src, want) in [
        ("t.a || t.b", "[a || b]"),
        // Associatif à gauche.
        ("t.a || t.b || t.c", "[[a || b] || c]"),
        ("t.a || (t.b || t.c)", "[a || [b || c]]"),
        // `+ - * / %` lient plus fort.
        ("t.a + 1 || t.b", "[(a + 1) || b]"),
        ("t.a || t.b + 1", "[a || (b + 1)]"),
        ("t.a || t.b * 2 - 1 || t.c", "[[a || ((b * 2) - 1)] || c]"),
        ("t.a / 100 || ',' || t.a % 100", "[[(a / 100) || ','] || (a % 100)]"),
        ("-t.a || 'x'", "[neg(a) || 'x']"),
        // Les comparaisons lient moins fort, des deux côtés.
        ("t.a || 'x' = t.b || 'y'", "[a || 'x'] = [b || 'y']"),
        ("t.a < 'x' || t.b", "a < ['x' || b]"),
        (
            "t.a between 'a' || t.b and 'z' || t.b",
            "a between ['a' || b] and ['z' || b]",
        ),
        ("t.a = 'x' || t.b and t.c = 'y'", "a = ['x' || b] and c = 'y'"),
        // Les fonctions de texte sont des appels ordinaires.
        (
            "upper(trim(:n)) || lpad(t.a, 2, '0')",
            "[upper(trim(:n)) || lpad(a, 2, '0')]",
        ),
    ] {
        let e = selected_expr(src);
        assert_eq!(text_shape(&e), want, "{src}");
    }
    // Partout où une expression est admise.
    ok("action a(code text, n int) as begin
          check length(trim(:code)) > 0 and upper(:code) <> 'X' || 'Y' else 'code';
          insert into t (a, b) values (upper(trim(:code)), 'n° ' || :n);
          update t set a = a || '-' || lpad(:n, 3, '0') where code = upper(trim(:code));
          return (:n / 100) || ',' || lpad(:n % 100, 2, '0') || ' €' as amount;
        end;");
    ok("predicate known(code text) as exists (select 1 from t x where x.code = upper(trim(:code)));");
    // Comptée dans le plafond d'opérateurs, comme `+`.
    let e = err(&format!(
        "view v() as select t.a{} as x from t t limit 1;",
        " || 'x'".repeat(1200)
    ));
    assert_eq!(e.code, "E0106", "{e:?}");
    // Un seul `|` n'est pas un opérateur.
    let e = err("view v() as select t.a | t.b as x from t t limit 1;");
    assert!(e.code == "E0110" && e.fix.contains("`||`"), "{e:?}");
}

#[test]
fn let_reads_a_value_with_a_select() {
    let d = ok("action a(id id) as begin
          let n = select count(*) filter (where x.done = true) from t x join u y on y.id = x.u where x.parent = :id;
          let price = select x.price * 2 from t x where x.id = :id;
          check :n < 3 else 'too_many';
          insert into t (parent, price) values (:id, :price);
        end;");
    let Decl::Action(a) = &d[0] else { panic!() };
    let Stmt::Let { name, select, .. } = &a.body[0] else {
        panic!("{:?}", a.body[0])
    };
    assert_eq!(name.name, "n");
    assert!(select.items.len() == 1 && select.items[0].alias.is_none());
    assert!(select.joins.len() == 1 && select.where_.is_some());
    assert!(
        matches!(&select.items[0].expr.kind, ExprKind::Call { name, star: true, filter: Some(_), .. } if name == "count")
    );
    let Stmt::Let { name, select, .. } = &a.body[1] else {
        panic!("{:?}", a.body[1])
    };
    assert_eq!(name.name, "price");
    assert!(matches!(select.items[0].expr.kind, ExprKind::Arith(ArithOp::Mul, ..)));
    assert!(matches!(&a.body[2], Stmt::Check { .. }));
    // `let ... = insert ... returning` reste ce qu'il était.
    let d = ok("action a() as begin let id = insert into t (a) values (1) returning id; end;");
    let Decl::Action(a) = &d[0] else { panic!() };
    assert!(matches!(&a.body[0], Stmt::Insert(i) if i.let_name.is_some()));
    // Formes fautives : la correction montre les deux formes de `let`.
    for src in [
        "action a() as begin let x = (select count(*) from t x where x.id = 1); end;",
        "action a() as begin let x = (select t.a from t t where t.id = :y); end;",
    ] {
        let e = err(src);
        assert_eq!(e.code, "E0110", "{src} -> {e:?}");
        assert!(
            e.fix.contains("returning id") && e.fix.contains("select <expr> from"),
            "{e:?}"
        );
    }
    // `page` n'a pas de sens pour une valeur.
    let e = err("action a() as begin let x = select t.id from t t where t.a = 1 page 10; end;");
    assert!(e.code == "E0110" && e.fix.contains("count(*)"), "{e:?}");
    // Un `select` nu dit comment nommer ce qu'il lit.
    let e = err("action a() as begin select count(*) from t x where x.a = 1; end;");
    assert!(e.code == "E0110" && e.fix.contains("let n = select"), "{e:?}");
    // Le point-virgule reste obligatoire.
    let e = err("action a() as begin let x = select t.a from t t where t.id = 1 end;");
    assert_eq!(e.code, "E0101", "{e:?}");
}

#[test]
fn operator_constructions() {
    // La règle `operator`.
    let d = ok("policy v: operator;");
    let Decl::Policy(p) = &d[0] else { panic!() };
    assert!(matches!(p.rule, PolicyRule::Operator));
    // `where` facultatif, `let n = update|delete`.
    let d = ok("action a() as begin
          update t set x = 1;
          delete from t;
          let n = update t set x = 1 where id = 1;
          let m = delete from t;
          return :n as n, :m as m;
        end;");
    let Decl::Action(a) = &d[0] else { panic!() };
    assert!(matches!(
        &a.body[0],
        Stmt::Update {
            cond: None,
            let_name: None,
            ..
        }
    ));
    assert!(matches!(
        &a.body[1],
        Stmt::Delete {
            cond: None,
            let_name: None,
            ..
        }
    ));
    assert!(matches!(&a.body[2], Stmt::Update { cond: Some(_), let_name: Some(n), .. } if n.name == "n"));
    assert!(matches!(&a.body[3], Stmt::Delete { cond: None, let_name: Some(n), .. } if n.name == "m"));
    // `put` et `delete` pour une action ; pas de `patch`.
    let d = ok(
        "expose action a as put \"/x/{id}\"; expose action b as delete \"/x/{id}\"; expose action clock_read as get \"/_test/clock\";",
    );
    let methods: Vec<Method> = d
        .iter()
        .map(|d| match d {
            Decl::Expose(e) => e.method,
            _ => panic!(),
        })
        .collect();
    assert_eq!(methods, [Method::Put, Method::Delete, Method::Get]);
    // Règle changée le 24 décembre 2026 (issue #11) : `patch` s'expose ;
    // une autre méthode reste refusée, et la correction les nomme.
    let d = ok("expose action a as patch \"/x\";");
    assert!(matches!(&d[0], Decl::Expose(e) if e.method == Method::Patch), "{d:?}");
    let e = err("expose action a as head \"/x\";");
    assert!(e.code == "E0101" && e.fix.contains("patch"), "{e:?}");
    // `schedule`.
    let d = ok("schedule run_jobs every interval '60 seconds';");
    let Decl::Schedule(s) = &d[0] else { panic!() };
    assert_eq!((s.action.name.as_str(), s.micros), ("run_jobs", 60_000_000));
    for src in [
        "schedule run_jobs;",
        "schedule run_jobs every 60;",
        "schedule run_jobs every interval 'often';",
        "schedule every interval '1 minute';",
    ] {
        let e = err(src);
        assert!(
            e.fix.contains("schedule") || e.fix.contains("interval '"),
            "{src} -> {e:?}"
        );
    }
}

/// `case when ... then ... [else ...] end` : la forme « recherchée », partout
/// où une expression est admise ; la forme `case x when ...` est refusée.
#[test]
fn case_expression() {
    let d = ok("view v(a int) as
        select case when t.n > :a then 'big' when t.n = :a then 'same' else 'small' end as size,
               case when t.n > 0 then t.n end as positive
        from t t where t.id = case when :a > 0 then :a else 1 end limit 1;");
    let Decl::View(v) = &d[0] else { panic!() };
    let ExprKind::Case { whens, els } = &v.select.items[0].expr.kind else {
        panic!("{:?}", v.select.items[0].expr)
    };
    assert_eq!(whens.len(), 2);
    assert!(matches!(whens[0].0.kind, ExprKind::Cmp(CmpOp::Gt, ..)));
    assert!(matches!(&whens[1].1.kind, ExprKind::Str(s) if s == "same"));
    assert!(matches!(els.as_deref().map(|e| &e.kind), Some(ExprKind::Str(s)) if s == "small"));
    assert!(matches!(&v.select.items[1].expr.kind, ExprKind::Case { whens, els: None } if whens.len() == 1));
    let Some(Expr {
        kind: ExprKind::Cmp(CmpOp::Eq, _, right),
        ..
    }) = &v.select.where_
    else {
        panic!()
    };
    assert!(matches!(right.kind, ExprKind::Case { .. }));
    // Imbriqué, et dans un calcul.
    ok(
        "view v() as select 1 + case when t.a = 1 then case when t.b = 2 then 3 else 4 end else 0 end as x from t t limit 1;",
    );
    // Dans une action : `set`, `values`, `check`, `return`.
    ok("action a(n int) as begin
          check case when :n > 0 then true else false end else 'neg';
          update t set label = case when :n > 9 then 'many' else 'few' end where id = 1;
          return case when :n = 0 then null else 100 / :n end as share;
        end;");
    for (src, fix) in [
        (
            "view v() as select case t.a when 1 then 2 end as x from t t limit 1;",
            "case when",
        ),
        (
            "view v() as select case when t.a = 1 then 2 as x from t t limit 1;",
            "end",
        ),
        (
            "view v() as select case when t.a = 1 2 end as x from t t limit 1;",
            "then",
        ),
        ("view v() as select case else 2 end as x from t t limit 1;", "case when"),
    ] {
        let e = err(src);
        assert!(e.fix.contains(fix), "{src} -> {e:?}");
    }
}

/// `let nom = <expr>;`, les appels `auth_*` et `check ... status n`.
#[test]
fn let_expression_account_calls_and_check_status() {
    let d = ok("action a(email text, password text, n int) as begin
          let total = :n * 2 + 1;
          let token = random_token();
          let uid = auth_signup(:email, :password);
          auth_set_password(:uid, :password);
          check :total < 10 else 'too_many' status 409;
          check :n > 0 else 'negative';
          return '/items/' || :uid as redirect;
        end;");
    let Decl::Action(a) = &d[0] else { panic!() };
    let Stmt::LetExpr { name, expr, .. } = &a.body[0] else {
        panic!("{:?}", a.body[0])
    };
    assert!(name.name == "total" && matches!(expr.kind, ExprKind::Arith(ArithOp::Add, ..)));
    assert!(
        matches!(&a.body[1], Stmt::LetExpr { expr, .. } if matches!(&expr.kind, ExprKind::Call { name, args, .. } if name == "random_token" && args.is_empty()))
    );
    assert!(
        matches!(&a.body[2], Stmt::LetExpr { expr, .. } if matches!(&expr.kind, ExprKind::Call { name, args, .. } if name == "auth_signup" && args.len() == 2))
    );
    assert!(matches!(&a.body[3], Stmt::Call { name, args, .. } if name.name == "auth_set_password" && args.len() == 2));
    assert!(matches!(&a.body[4], Stmt::Check { code, status: Some((409, _)), .. } if code == "too_many"));
    assert!(matches!(&a.body[5], Stmt::Check { status: None, .. }));
    // Statut hors liste : refusé, la correction donne la liste.
    for bad in ["500", "200", "401", "410"] {
        let e = err(&format!("action a() as begin check 1 = 1 else 'x' status {bad}; end;"));
        assert!(
            e.code == "E0101" && e.fix.contains("400") && e.fix.contains("409") && e.fix.contains("422"),
            "{e:?}"
        );
    }
    for good in ["400", "403", "404", "409", "422"] {
        ok(&format!("action a() as begin check 1 = 1 else 'x' status {good}; end;"));
    }
    // Un appel qui n'est pas `auth_*` n'est pas une instruction.
    let e = err("action a() as begin now(); end;");
    assert!(e.fix.contains("auth_set_password"), "{e:?}");
    // Le point-virgule reste obligatoire.
    assert_eq!(err("action a() as begin let x = 1 end;").code, "E0101");
}

#[test]
fn a_dotted_alias_names_an_object_and_its_key() {
    let d = ok(
        "view v(id id) as select b.id, s.id as service.id, s.name as service.name, s.price as price
           from bookings b join services s on s.id = b.service_id where b.id = :id order by service.name limit 5;",
    );
    let Decl::View(v) = &d[0] else { panic!() };
    let names: Vec<(Option<&str>, Option<&str>)> = v
        .select
        .items
        .iter()
        .map(|i| {
            (
                i.object.as_ref().map(|o| o.name.as_str()),
                i.alias.as_ref().map(|a| a.name.as_str()),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            (None, None),
            (Some("service"), Some("id")),
            (Some("service"), Some("name")),
            (None, Some("price"))
        ]
    );
    // Un seul niveau.
    let e = err("view v() as select s.id as a.b.c from services s limit 1;");
    assert!(e.code == "E0220" && e.message.contains("one level"), "{e:?}");
    // Ni mot réservé, ni majuscule, ni clé manquante.
    assert_eq!(
        err("view v() as select s.id as a.from from services s limit 1;").code,
        "E0101"
    );
    assert_eq!(
        err("view v() as select s.id as a. from services s limit 1;").code,
        "E0101"
    );
    assert_eq!(
        err("view v() as select s.id as a.B from services s limit 1;").code,
        "E0103"
    );
    // Le `return` d'une action rend des valeurs plates.
    let e = err("action a(id id) as begin return :id as item.id; end;");
    assert!(e.code == "E0220" && e.fix.contains("as item_id"), "{e:?}");
}

#[test]
fn a_view_reads_its_checks_and_its_maximum_page_size() {
    let d = ok("view v(staff_id id, day date) as
           check :day >= today() else 'too_early'
           check exists (select 1 from staff s where s.id = :staff_id) else 'unknown_staff' status 404
           select b.id from bookings b where b.staff_id = :staff_id order by b.start, b.id page 50 max 100;");
    let Decl::View(v) = &d[0] else { panic!() };
    let checks: Vec<(&str, Option<u16>)> = v
        .checks
        .iter()
        .map(|k| (k.code.as_str(), k.status.map(|s| s.0)))
        .collect();
    assert_eq!(checks, [("too_early", None), ("unknown_staff", Some(404))]);
    assert_eq!((v.page.map(|p| p.0), v.page_max.map(|p| p.0)), (Some(50), Some(100)));
    // Sans eux : rien.
    let d = ok("view v() as select b.id from bookings b where b.id = 1 page 50;");
    let Decl::View(v) = &d[0] else { panic!() };
    assert!(v.checks.is_empty() && v.page_max.is_none());

    // Pas de `;` après un `check` de vue ; les statuts d'une action.
    let e = err("view v(n int) as check :n > 0 else 'bad'; select b.id from bookings b limit 1;");
    assert!(e.code == "E0101" && e.fix.contains("takes no `;`"), "{e:?}");
    let e = err("view v(n int) as check :n > 0 else 'bad' status 500 select b.id from bookings b limit 1;");
    assert!(e.code == "E0101" && e.message.contains("status 500"), "{e:?}");
    assert_eq!(
        err("view v(n int) as check :n > 0 select b.id from bookings b limit 1;").code,
        "E0101"
    );
    // `max` ne suit que `page n`, avec un entier.
    let e = err("view v() as select b.id from bookings b limit 5 max 10;");
    assert!(
        e.code == "E0101" && e.fix.contains("`max` follows a page size only"),
        "{e:?}"
    );
    assert_eq!(err("view v() as select b.id from bookings b page 5 max;").code, "E0101");
    // Un prédicat n'a pas de `check`.
    let e = err("predicate p(n int) as check :n > 0 else 'bad' :n > 0;");
    assert!(e.code == "E0101" && e.fix.contains("has no `check`"), "{e:?}");

    // `limit` : paramètre d'une page et argument nommé, rien d'autre.
    let d = ok(
        "page \"/a\" (cursor text = null, limit int = null) load a = v(cursor => :cursor, limit => :limit) render \"a.html\";",
    );
    let Decl::Page(p) = &d[0] else { panic!() };
    assert_eq!(p.params[1].name.name, "limit");
    assert_eq!(p.loads[0].args[1].0.name, "limit");
    // Un paramètre peut porter un nom réservé ; le nom d'un `load`, non.
    for src in [
        "view v(limit int) as select b.id from bookings b limit 1;",
        "action a(limit int) as begin return :limit as n; end;",
        "predicate p(limit int) as :limit > 0;",
        "download \"/f/{id}\" (id id, limit int = null) from v(id => :id);",
        "page \"/a\" (order int = null) render \"a.html\";",
    ] {
        ok(src);
    }
    let src = "page \"/a\" (n int = null) load limit = v() render \"a.html\";";
    let e = err(src);
    assert!(e.code == "E0101" && e.message.contains("reserved word"), "{src}: {e:?}");
}

/// `returns <vue>(<param> => <nom>, ...)` : après le chemin et `status`, des
/// noms nus pour valeurs.
#[test]
fn expose_returns() {
    let d = ok(
        "expose action a as post \"/api/a\" status 201 returns one(id => id, day => day); expose action b as put \"/api/b\" returns mine(); expose action c as delete \"/api/c\";",
    );
    let Decl::Expose(e) = &d[0] else { panic!() };
    let r = e.returns.as_ref().unwrap();
    assert_eq!((e.status, r.view.name.as_str()), (Some(201), "one"));
    let args: Vec<(&str, &str)> = r.args.iter().map(|(p, n)| (p.name.as_str(), n.name.as_str())).collect();
    assert_eq!(args, [("id", "id"), ("day", "day")]);
    assert!(
        matches!(&d[1], Decl::Expose(e) if e.status.is_none() && e.returns.as_ref().is_some_and(|r| r.args.is_empty()))
    );
    assert!(matches!(&d[2], Decl::Expose(e) if e.returns.is_none()));
    // Une valeur est un nom : ni paramètre, ni littéral, ni session.
    for bad in [":id", "3", "'x'", "session.user_id", "null"] {
        let e = err(&format!("expose action a as post \"/api/a\" returns one(id => {bad});"));
        assert!(e.code == "E0101" && e.fix.contains("without `:`"), "{bad}: {e:?}");
    }
    // `status` précède `returns` ; les arguments sont nommés.
    assert_eq!(
        err("expose action a as post \"/api/a\" returns one(id => id) status 201;").code,
        "E0101"
    );
    assert_eq!(err("expose action a as post \"/api/a\" returns one(id);").code, "E0101");
    assert_eq!(err("expose action a as post \"/api/a\" returns one;").code, "E0101");
}

/// `migrate` : les quatre formes, et rien d'autre.
#[test]
fn migrate_declarations() {
    let d = ok("migrate drop table old_notes;
        migrate drop column notes.body;
        migrate rename table memos to notes;
        migrate rename column notes.title to name;");
    let ops: Vec<&MigrateOp> = d
        .iter()
        .map(|d| match d {
            Decl::Migrate(m) => &m.op,
            _ => panic!(),
        })
        .collect();
    assert!(matches!(ops[0], MigrateOp::DropTable(t) if t.name == "old_notes"));
    assert!(matches!(ops[1], MigrateOp::DropColumn(t, c) if t.name == "notes" && c.name == "body"));
    assert!(matches!(ops[2], MigrateOp::RenameTable(a, b) if a.name == "memos" && b.name == "notes"));
    assert!(
        matches!(ops[3], MigrateOp::RenameColumn(t, a, b) if t.name == "notes" && a.name == "title" && b.name == "name")
    );
    for src in [
        "migrate notes;",
        "migrate drop notes;",
        "migrate drop column notes;",
        "migrate rename table memos notes;",
        "migrate rename column notes.title name;",
        "migrate drop table notes cascade;",
        "migrate set notes.title = 'x';",
    ] {
        let e = err(src);
        assert!(e.code == "E0101" && e.fix.contains("migrate"), "{src} -> {e:?}");
    }
}

#[test]
fn effect_declaration() {
    let d = ok("effect send_mail(to text, subject text, body text) as
        post \"https://api.mail.example/v1/messages/{to}\"
        query (lang => 'fr', \"api-version\" => 2)
        header \"Authorization\" = 'Bearer ' || secret('MAIL_KEY')
        header \"X-To\" = :to
        json (to => :to, \"htmlContent\" => :body, from => 'noreply')
        retry 5
        then mail_sent(to => :to, status => response.status, body => response.body)
        else mail_failed(to => :to, status => response.status);");
    let Decl::Effect(e) = &d[0] else { panic!() };
    assert_eq!(e.name.name, "send_mail");
    assert_eq!(e.params.len(), 3);
    assert_eq!(e.method, Method::Post);
    assert_eq!(e.url.0, "https://api.mail.example/v1/messages/{to}");
    assert_eq!(
        e.query.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
        ["lang", "api-version"]
    );
    assert_eq!(e.headers.len(), 2);
    assert_eq!(e.headers[0].name, "Authorization");
    assert!(matches!(e.headers[0].value.kind, ExprKind::Concat(..)));
    let (json, _) = e.json.as_ref().unwrap();
    // Une clé est un nom nu (même réservé) ou une chaîne entre guillemets.
    assert_eq!(
        json.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
        ["to", "htmlContent", "from"]
    );
    assert_eq!(e.retry.map(|r| r.0), Some(5));
    let then = e.then.as_ref().unwrap();
    assert_eq!(then.action.name, "mail_sent");
    assert_eq!(
        then.args[1].1.kind,
        ExprKind::Column {
            table: Some("response".into()),
            name: "status".into()
        }
    );
    assert_eq!(e.els.as_ref().unwrap().action.name, "mail_failed");

    // La forme la plus courte.
    let d = ok("effect ping() as get \"https://example.com/\";");
    let Decl::Effect(e) = &d[0] else { panic!() };
    assert!(e.query.is_empty() && e.headers.is_empty() && e.json.is_none());
    assert!(e.retry.is_none() && e.then.is_none() && e.els.is_none());
    for (method, m) in [("get", Method::Get), ("put", Method::Put), ("delete", Method::Delete)] {
        let d = ok(&format!("effect e() as {method} \"https://example.com/\";"));
        let Decl::Effect(e) = &d[0] else { panic!() };
        assert_eq!(e.method, m);
    }
    // Rapport n° 84, m4 : `else not_found` mal placé dit où le mettre.
    let e = err("policy a: session.user_id = 1 unscoped (t) else not_found;");
    assert!(
        e.code == "E0101" && e.fix.contains("right after the condition"),
        "{e:?}"
    );
    // Issue #12 : une attente constante entre les tentatives, de 1 s à 2 h.
    let d = ok("effect e() as post \"https://example.com/\" retry 20 every interval '30 seconds';");
    let Decl::Effect(e) = &d[0] else { panic!() };
    assert_eq!(e.retry_every.map(|r| r.0), Some(30_000_000));
    for bad in ["'0 seconds'", "'3 hours'", "'soon'"] {
        let e = err(&format!(
            "effect e() as post \"https://example.com/\" retry 2 every interval {bad};"
        ));
        assert_eq!(e.code, "E0110", "{bad}: {e:?}");
    }
}

#[test]
fn effect_syntax_errors() {
    for src in [
        // L'URL est un littéral entre guillemets doubles.
        "effect e(u text) as get :u;",
        "effect e() as get 'https://example.com/';",
        "effect e() as get \"https://example.com/\" || 'x';",
        // Règle changée le 24 décembre 2026 (issue #11) : `patch` est admis.
        "effect e() as head \"https://example.com/\";",
        "effect e() \"https://example.com/\";",
        // Les clauses viennent dans un seul ordre, une fois.
        "effect e() as post \"https://example.com/\" json (a => 1) header \"X\" = 'y';",
        "effect e() as post \"https://example.com/\" retry 2 json (a => 1);",
        "effect e() as post \"https://example.com/\" else a() then b();",
        "effect e() as post \"https://example.com/\" json (a => 1) json (b => 2);",
        "effect e() as post \"https://example.com/\" retry;",
        "effect e() as post \"https://example.com/\" json ();",
        "effect e() as post \"https://example.com/\" json (a = 1);",
        "effect e() as post \"https://example.com/\" header X = 'y';",
        "effect e() as post \"https://example.com/\" then a(1);",
        "effect e() as post \"https://example.com/\"",
    ] {
        let e = err(src);
        assert!(e.code == "E0101" || e.code == "E0110", "{src}: {e:?}");
    }
}

#[test]
fn perform_statement() {
    let d = ok("action a(email text) as begin
        perform send_mail(to => :email, subject => 'Hello ' || :email, from => 'x');
        perform ping();
    end;");
    let Decl::Action(a) = &d[0] else { panic!() };
    let Stmt::Perform { effect, args, .. } = &a.body[0] else {
        panic!()
    };
    assert_eq!(effect.name, "send_mail");
    assert_eq!(
        args.iter().map(|a| a.0.name.as_str()).collect::<Vec<_>>(),
        ["to", "subject", "from"]
    );
    assert!(matches!(args[1].1.kind, ExprKind::Concat(..)));
    assert!(matches!(&a.body[1], Stmt::Perform { args, .. } if args.is_empty()));
    for src in [
        "action a() as begin perform send_mail(:email); end;",
        "action a() as begin perform send_mail(to => :email) end;",
        "action a() as begin perform (to => :email); end;",
        "action a() as begin perform send_mail; end;",
    ] {
        assert_eq!(err(src).code, "E0101", "{src}");
    }
    // `effect` et `perform` ne sont pas réservés : une colonne peut s'appeler ainsi.
    ok("table t (id id primary key, effect text, perform int);");
}

// ---- Décimaux ----

/// `12.50` est un littéral décimal, `decimal(2)` un type ; ni `3.`, ni `.5`,
/// ni un exposant ne sont des nombres.
#[test]
fn decimal_literals_and_types() {
    use lingot_syntax::lexer::{Tok, lex};
    let toks = |src: &str| -> (Vec<Tok>, Vec<&'static str>) {
        let (t, e) = lex(0, "app.lingot", src);
        (
            t.into_iter().map(|t| t.tok).filter(|t| *t != Tok::Eof).collect(),
            e.iter().map(|e| e.code).collect(),
        )
    };
    let dec = |s: &str| Tok::Dec(s.to_string());
    let int = |s: &str| Tok::Int(s.to_string());
    assert_eq!(toks("12.50"), (vec![dec("12.50")], vec![]));
    assert_eq!(toks("0.05 7"), (vec![dec("0.05"), int("7")], vec![]));
    assert_eq!(toks("-0.5"), (vec![Tok::Minus, dec("0.5")], vec![]));
    assert_eq!(toks("1.5.2").0[..2], [dec("1.5"), Tok::Dot]);
    // Un alias suivi d'une colonne reste un chemin.
    assert_eq!(toks("t1.x").1, Vec::<&str>::new());
    assert_eq!(toks("t.c1").1, Vec::<&str>::new());
    // Une seule erreur chacun, et le nombre voulu pour la suite de l'analyse.
    assert_eq!(toks("3."), (vec![int("3")], vec!["E0105"]));
    assert_eq!(toks(".5"), (vec![dec("0.5")], vec!["E0105"]));
    assert_eq!(toks("1e3"), (vec![int("1")], vec!["E0110"]));
    assert_eq!(toks("1.5e-3"), (vec![dec("1.5")], vec!["E0110"]));
    assert_eq!(toks("2E+6"), (vec![int("2")], vec!["E0110"]));
    // Un mot qui commence par `e` après un nombre n'est pas un exposant.
    assert_eq!(toks("limit 5 else").1, Vec::<&str>::new());

    // Le type, dans une table et dans une liste de paramètres.
    let src = "table t (id id primary key, price decimal(2) not null default 9.99, rate decimal(9) default -0.5);
view v(lo decimal(2) = 0.5, hi decimal(4) = -1) as select t.id from t t where t.price between :lo and :hi limit 1;";
    let text = format!("{:?}", ok(src));
    for part in [
        "name: \"decimal(2)\"",
        "name: \"decimal(9)\"",
        "name: \"decimal(4)\"",
        "Dec(999, 2)",
        "Dec(-5, 1)",
        "Dec(5, 1)",
        "Int(-1)",
    ] {
        assert!(text.contains(part), "{part} not in {text}");
    }
    // Refusés : une échelle hors de 1 à 9, une précision, trop de chiffres.
    for (src, code, fix) in [
        ("table t (id id primary key, x decimal(0));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(10));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(x));", "E0101", "from 1 to 9"),
        ("table t (id id primary key, x decimal(8, 2));", "E0101", "no precision"),
        (
            "table t (id id primary key, x decimal(2 not null);",
            "E0101",
            "from 1 to 9",
        ),
        ("table t (id id primary key, x numeric(8, 2));", "E0110", "`decimal(s)`"),
        (
            "view v(x decimal(12)) as select t.id from t t limit 1;",
            "E0101",
            "from 1 to 9",
        ),
        (
            "view v() as select t.id from t t where t.x = 0.1234567891 limit 1;",
            "E0101",
            "at most 9 digits",
        ),
        (
            "view v() as select t.id from t t where t.x = 99999999999999999999.5 limit 1;",
            "E0101",
            "fewer digits",
        ),
        ("view v() as select t.id from t t limit 2.5;", "E0101", ""),
    ] {
        let e = err(src);
        assert_eq!(e.code, code, "{src} -> {e:?}");
        assert!(!e.fix.is_empty() && e.fix.contains(fix), "{src} -> {e:?}");
    }
}
