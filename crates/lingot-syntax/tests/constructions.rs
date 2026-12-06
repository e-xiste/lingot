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
    let e = err("action a() as begin update t set x = 1; end;");
    assert!(e.code == "E0101" && e.fix.contains("where"));
    let e = err("action a() as begin delete from t; end;");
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
            "view v() as select t.a / 2 as x from t t limit 1;",
            "division and modulo",
        ),
        (
            "view v() as select t.a % 2 as x from t t limit 1;",
            "division and modulo",
        ),
        (
            "view v() as select t.id from t t where t.at > now() - interval '7 days' limit 1;",
            "today() - 7",
        ),
        (
            "view v() as select t.id from t t where t.name like 'a%' limit 1;",
            "lower",
        ),
        (
            "view v() as select case when t.a = 1 then 2 end as x from t t limit 1;",
            "coalesce",
        ),
        ("view v() as select t.id from t t, u u limit 1;", "join"),
        ("view v() as select t.id from (select 1) t limit 1;", "exists"),
        ("table t (id id primary key, name varchar(20));", "`text`"),
        ("table t (id id primary key, x int check (x > 0));", "actions"),
        ("table t (id id primary key, x float default 1.5);", "`int`"),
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
        ("action a() as begin let x = select 1; end;", "returning"),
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
    // Ni division ni modulo, où qu'ils soient.
    for src in [
        "view v() as select t.a / 2 as x from t t limit 1;",
        "view v() as select t.a * 2 % 3 as x from t t limit 1;",
        "view v() as select t.id from t t where t.a = 4 / 2 limit 1;",
        "action a() as begin update t set a = a / 2 where id = 1; end;",
    ] {
        let e = err(src);
        assert_eq!(e.code, "E0110", "{src} -> {e:?}");
        assert!(e.fix.contains("`+`, `-` and `*`"), "{e:?}");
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
        "<input {{#if a}}checked{{/if}}>",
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
