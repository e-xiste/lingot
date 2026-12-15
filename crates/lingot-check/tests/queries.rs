//! Requêtes : tri et groupement par expression, suites `generate_series`,
//! parcours déclaré `scan (...)`, recherche `contains`. Ce que la
//! vérification accepte, refuse et planifie.

use lingot_check::ir::{Access, CExpr, CStmt, Program, UnOp};
use lingot_check::report::{access, access_json, access_text, explain, explain_json, explain_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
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
page \"/login\" () render \"login.html\";
";

const CATALOGUE: &str = "view catalogue() as
  select s.id, s.name, s.price from services s where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;";

const ADMIN: &str = "view all_bookings(q text = null) as
  select b.id, b.client, s.name as service, b.start
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q)) or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 20 scan (bookings);
policy all_bookings: is_staff();";

const SLOTS: &str = "view free_slots(staff_id id, day date, minutes int) as
  select :day + interval '9 hours' + g.value * interval '15 minutes' as start
  from generate_series(0, 35) g
  where :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute' <= :day + interval '18 hours'
    and not exists (select 1 from bookings b
      where b.staff_id = :staff_id
        and b.start < :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute'
        and b.start > :day + interval '9 hours' + g.value * interval '15 minutes' - interval '4 hours'
        and b.start + b.duration_min * interval '1 minute' > :day + interval '9 hours' + g.value * interval '15 minutes')
  order by g.value limit 36;
policy free_slots: public;";

fn src(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

/// (code, message, correction) de chaque erreur ; chacune a sa correction.
fn errs(extra: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&src(extra));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

fn codes(extra: &str) -> Vec<&'static str> {
    errs(extra).into_iter().map(|e| e.0).collect()
}

fn prog(extra: &str) -> Program {
    let res = check(&src(extra));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn plan(p: &Program, view: &str) -> String {
    explain(p, view).unwrap().plan.join("\n")
}

/// Une vue de liste sur `bookings`, bornée par `staff_id`.
fn listing(select: &str, tail: &str) -> String {
    format!(
        "view v(staff_id id) as select {select} from bookings b where b.staff_id = :staff_id {tail}; policy v: is_staff();"
    )
}

/// L'unique erreur d'une source, qui doit porter ce code et ces mots.
fn refused(extra: &str, code: &str, message: &str, fix: &str) {
    let got = errs(extra);
    assert_eq!(got.len(), 1, "{extra}\n{got:#?}");
    assert_eq!(got[0].0, code, "{extra}\n{got:#?}");
    assert!(got[0].1.contains(message), "{extra}\n{got:#?}");
    assert!(got[0].2.contains(fix), "{extra}\n{got:#?}");
}

// ---- Tri par expression ----

#[test]
fn a_sort_on_columns_is_still_served_by_an_index() {
    // Colonnes nues, ou l'alias d'une colonne projetée : l'index sert le tri.
    for (select, order) in [
        ("b.id, b.start", "b.start desc, b.id"),
        ("b.id, b.start as at", "at desc, b.id"),
    ] {
        let p = prog(&listing(select, &format!("order by {order} limit 50")));
        let q = &p.views[0].query;
        assert!(q.sort.is_empty(), "{order}");
        let text = plan(&p, "v");
        assert!(
            text.contains("using i/bookings/staff_id+start~desc where staff_id = :staff_id"),
            "{text}"
        );
        assert!(!text.contains("Sort in memory"), "{text}");
    }
    // L'alias sert aussi une vue paginée.
    let p = prog(&listing("b.id, b.start as at", "order by at desc, b.id page 20"));
    assert!(p.views[0].query.sort.is_empty());
}

#[test]
fn a_sort_on_an_expression_is_done_in_memory() {
    let p = prog(&listing(
        "b.id, b.client",
        "order by b.price * b.duration_min desc, lower(b.client), b.id limit 50",
    ));
    let q = &p.views[0].query;
    assert_eq!(q.sort.len(), 3);
    assert!(matches!(q.sort[0].expr, CExpr::Arith(..)) && q.sort[0].desc);
    assert!(matches!(q.sort[1].expr, CExpr::Lower(_)));
    let text = plan(&p, "v");
    assert!(text.contains("Sort in memory on 3 column(s)"), "{text}");
    // `limit` borne le résultat, pas la lecture : rien n'est promis.
    assert_eq!(explain(&p, "v").unwrap().rows_read_bound, None);

    // L'alias d'une colonne calculée : la même clé que la projection.
    let p = prog(&listing(
        "b.id, b.price * b.duration_min as amount",
        "order by amount desc, b.id limit 50",
    ));
    let q = &p.views[0].query;
    assert_eq!(q.sort.len(), 2);
    assert_eq!(q.sort[0].expr, q.project[1]);
}

#[test]
fn a_paged_view_sorts_only_on_what_an_index_serves() {
    for order in [
        "b.price * b.duration_min desc, b.id",
        "lower(b.client), b.id",
        "amount, b.id",
    ] {
        refused(
            &listing("b.id, b.price * 2 as amount", &format!("order by {order} page 20")),
            "E0403",
            "cannot be served by an index",
            "use `limit n`",
        );
    }
    // Un alias nommé `id` n'est pas la colonne `id` : le tri doit finir par
    // la clé de la table.
    refused(
        &listing("b.client as id", "order by b.start, id page 20"),
        "E0403",
        "must end with a unique column",
        "x.id",
    );
    refused(
        &listing("b.id as key, b.client", "order by b.start, key page 20"),
        "E0403",
        "must end with a unique column",
        "x.id",
    );
}

#[test]
fn sort_keys_that_are_refused() {
    // Ni position, ni constante.
    for order in ["1", ":staff_id", "now()"] {
        refused(
            &listing("b.id", &format!("order by {order} limit 10")),
            "E0403",
            "reads no column",
            "`order by 1` does not exist",
        );
    }
    // Un agrégat ne se calcule pas dans le tri.
    refused(
        &listing(
            "b.client, count(*) as n",
            "group by b.client order by count(*) desc limit 10",
        ),
        "E0403",
        "cannot compute an aggregate",
        "order by its alias",
    );
    // Ni sous-requête, ni prédicat qui en cache une.
    for order in [
        "exists (select 1 from services s where s.id = b.service_id)",
        "is_staff()",
        "(select count(*) from services s where s.id = b.service_id)",
        "nb",
    ] {
        refused(
            &listing(
                "b.id, (select count(*) from services s where s.id = b.service_id) as nb",
                &format!("order by {order}, b.id limit 10"),
            ),
            "E0403",
            "cannot read a subquery",
            "a subquery cannot be a sort key",
        );
    }
    // Dans un `insert ... select`, un tri calculé exige `limit`.
    let insert = |tail: &str| {
        format!(
            "table archive (id id primary key, client text not null);
          action a(staff_id id) as begin
            insert into archive (client) select b.client from bookings b where b.staff_id = :staff_id {tail};
          end; policy a: is_staff();"
        )
    };
    refused(
        &insert("order by b.price * 2"),
        "E0403",
        "needs a `limit`",
        "add `limit n`",
    );
    assert_eq!(codes(&insert("order by b.price * 2 limit 5")), [""; 0]);
}

// ---- Groupement par expression ----

const REVENUE: &str = "view revenue(staff_id id) as
  select date(b.start) as day, sum(b.price) as total, count(*) as n
  from bookings b where b.staff_id = :staff_id
  group by date(b.start) order by total desc, day limit 100;
policy revenue: is_staff();";

#[test]
fn group_by_takes_an_expression() {
    let p = prog(REVENUE);
    let q = &p.views[0].query;
    assert!(q.grouped);
    assert!(matches!(&q.group_by[..], [CExpr::Unary(UnOp::DateOf, _)]));
    // La colonne projetée est la clé de groupe ; le tri suit l'agrégat
    // projeté, par son alias, puis la clé.
    assert_eq!(q.project[0], CExpr::GroupKey(0));
    assert_eq!(q.sort.len(), 2);
    assert_eq!((&q.sort[0].expr, q.sort[0].desc), (&q.project[1], true));
    assert_eq!(q.sort[1].expr, CExpr::GroupKey(0));
    let text = plan(&p, "revenue");
    assert!(text.contains("Aggregate 1 group column(s), 2 aggregate(s)"), "{text}");

    // Le tri par l'expression elle-même, et plusieurs clés.
    let p = prog(&listing(
        "date(b.start) as day, b.service_id, count(*) as n",
        "group by date(b.start), b.service_id order by date(b.start) desc, b.service_id limit 100",
    ));
    let q = &p.views[0].query;
    assert_eq!(q.sort[0].expr, CExpr::GroupKey(0));
    assert_eq!(q.sort[1].expr, CExpr::GroupKey(1));
}

#[test]
fn group_by_refuses_what_it_cannot_group() {
    // Une colonne projetée doit être l'expression groupée, pas son opérande.
    refused(
        &listing("b.start, count(*) as n", "group by date(b.start) limit 10"),
        "E0214",
        "neither grouped nor aggregated",
        "select the same expression",
    );
    for (group, message) in [
        ("sum(b.price)", "cannot contain an aggregate or a subquery"),
        ("is_staff()", "cannot contain an aggregate or a subquery"),
        ("1", "reads no column"),
        (":staff_id", "reads no column"),
    ] {
        refused(
            &listing("count(*) as n", &format!("group by {group} limit 10")),
            "E0214",
            message,
            "group by a column or an expression",
        );
    }
    // Le tri d'une vue groupée : une expression du groupe ou un agrégat projeté.
    for order in ["b.price", "date(b.start) + b.price", "extract(hour from b.start)"] {
        refused(
            &listing(
                "date(b.start) as day, count(*) as n",
                &format!("group by date(b.start) order by {order} limit 10"),
            ),
            "E0214",
            "neither a `group by` expression nor a selected aggregate",
            "order by total desc",
        );
    }
    // Une vue paginée n'agrège toujours pas.
    assert_eq!(
        codes(&listing(
            "date(b.start) as day, count(*) as n",
            "group by date(b.start) order by day page 10"
        )),
        ["E0403"]
    );
}

// ---- Suites ----

/// Une vue sur une suite, avec ces bornes.
fn series(args: &str) -> String {
    format!(
        "view v(n int, m int = null) as select g.value from generate_series({args}) g order by g.value limit 1000; policy v: public;"
    )
}

#[test]
fn a_series_leads_a_view() {
    let p = prog(&series("1, :n, 5"));
    let v = &p.views[0];
    let g = v.query.series.as_ref().unwrap();
    assert_eq!(g.first, CExpr::Const(lingot_check::ir::Value::Int(1)));
    assert_eq!(g.last, CExpr::Param(0));
    assert!(g.step.is_some() && g.filter.is_empty());
    assert!(v.query.steps.is_empty() && v.query.sort.is_empty());
    assert_eq!(v.query.project, [CExpr::SeriesValue(g.slot)]);
    assert!(g.slot < v.nslots);
    let e = explain(&p, "v").unwrap();
    assert_eq!(
        e.plan,
        [
            "Policy public",
            "Series generate_series(1, :n, 5), at most 1000 values",
            "Limit 1000"
        ]
    );
    assert!(!e.full_scan && !e.declared_scan && e.indexes.is_empty());
    assert!(access(&p)[0].reads.is_empty());

    // Un tri décroissant se fait en mémoire ; un calcul borne la suite.
    let p = prog(
        "view v(n int) as select g.value * 2 as twice from generate_series(0, :n - 1) g order by g.value desc limit 10; policy v: public;",
    );
    assert_eq!(p.views[0].query.sort.len(), 1);
    assert!(matches!(
        p.views[0].query.series.as_ref().unwrap().last,
        CExpr::Arith(..)
    ));
}

#[test]
fn the_free_slots_example_bounds_its_subquery_by_computed_values() {
    let p = prog(SLOTS);
    let v = &p.views[0];
    let g = v.query.series.as_ref().unwrap();
    // Deux conditions ne lisent que la suite : elles la filtrent.
    assert!(v.query.pre.is_empty() && v.query.steps.is_empty());
    assert_eq!(g.filter.len(), 2);
    let CExpr::Exists { query, negated: true } = &g.filter[1] else {
        panic!("{:?}", g.filter[1]);
    };
    // L'égalité borne le préfixe, les deux inégalités calculées à partir de
    // `g.value` bornent `start` ; la fin de la réservation reste un filtre.
    let step = &query.steps[0];
    let Access::Range { index, eq, lo, hi, .. } = &step.access else {
        panic!("{:?}", step.access);
    };
    let t = &p.schema.tables[step.table];
    let cols: Vec<&str> = t.indexes[*index]
        .cols
        .iter()
        .map(|k| t.cols[k.col].name.as_str())
        .collect();
    assert_eq!(cols, ["staff_id", "start"]);
    assert_eq!(eq.len(), 1);
    let reads_series = |b: &Option<(CExpr, bool)>| {
        let mut slots = Vec::new();
        lingot_check::compile::slots_of(&b.as_ref().unwrap().0, &mut slots);
        slots == [g.slot] && !b.as_ref().unwrap().1
    };
    assert!(reads_series(lo) && reads_series(hi));
    assert_eq!(step.on.len(), 1);
    assert!(!step.unbounded);

    let e = explain(&p, "free_slots").unwrap();
    let text = e.plan.join("\n");
    assert!(
        text.contains("Series generate_series(0, 35), at most 1000 values"),
        "{text}"
    );
    assert!(
        text.contains("IndexRange bookings using i/bookings/staff_id+start where staff_id = :staff_id and start > :day + interval '9 hours' + generate_series.value * interval '15 minutes' - interval '4 hours' and start < "),
        "{text}"
    );
    assert_eq!(e.indexes, ["i/bookings/staff_id+start"]);
    assert_eq!(e.rows_read_bound, None);
    assert_eq!(access(&p)[0].reads, ["bookings"]);
}

#[test]
fn a_series_joins_tables_by_equality() {
    // La table jointe est atteinte par une égalité avec `g.value`.
    let p = prog(
        "view v() as select g.value, s.name from generate_series(0, 9) g join services s on s.price = g.value order by g.value limit 100; policy v: public;",
    );
    let q = &p.views[0].query;
    assert!(q.series.is_some() && q.sort.is_empty());
    assert!(matches!(&q.steps[0].access, Access::Range { eq, .. } if eq.len() == 1) && !q.steps[0].unbounded);
    let text = plan(&p, "v");
    assert!(
        text.contains("Lookup IndexRange services using i/services/price where price = generate_series.value"),
        "{text}"
    );
    // Jointe à gauche : la suite garde ses valeurs sans ligne.
    let p = prog(
        "view v() as select g.value, s.name from generate_series(0, 9) g left join services s on s.price = g.value order by g.value limit 100; policy v: public;",
    );
    assert!(p.views[0].query.steps[0].left);
    // Un tri sur la table jointe se fait en mémoire.
    let p = prog(
        "view v() as select g.value, s.name from generate_series(0, 9) g join services s on s.price = g.value order by s.name limit 100; policy v: public;",
    );
    assert_eq!(p.views[0].query.sort.len(), 1);
    // Sans égalité, la table jointe est un parcours complet, et `scan` ne
    // s'y propose pas.
    let got = errs(
        "view v() as select g.value, s.name from generate_series(0, 9) g join services s on s.price > g.value order by g.value limit 100; policy v: public;",
    );
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "E0401");
    assert!(!got[0].2.contains("scan ("), "{}", got[0].2);
    // Groupée, avec `array(...)` corrélé à la valeur.
    prog(
        "view v() as select g.value % 2 as parity, count(*) as n from generate_series(1, 9) g group by g.value % 2 order by parity limit 10; policy v: public;",
    );
    prog(
        "view v() as select g.value, array(select s.name from services s where s.price = g.value order by s.name, s.id limit 5) as names from generate_series(0, 9) g order by g.value limit 100; policy v: public;",
    );
    // `returns one` avec un agrégat.
    prog(
        "view v(n int) returns one as select count(*) as n, coalesce(sum(g.value), 0) as total from generate_series(1, :n) g; policy v: public;",
    );
}

#[test]
fn a_series_is_refused_where_it_does_not_belong() {
    let view = |body: &str| format!("view v(n int, m int = null) as {body}; policy v: public;");
    // Bornes : des `int` constants pour la requête, jamais nuls.
    refused(
        &series("0"),
        "E0407",
        "takes 2 or 3 arguments, found 1",
        "generate_series(<first>, <last>)",
    );
    refused(
        &series("0, 1, 1, 1"),
        "E0407",
        "found 4",
        "generate_series(<first>, <last>, <step>)",
    );
    refused(
        &series("0, 'x'"),
        "E0205",
        "last value of `generate_series`: expected `int`, found `text`",
        "int",
    );
    refused(&series("null, 3"), "E0205", "first value of `generate_series`", "int");
    refused(
        &series("0, :m"),
        "E0407",
        "the last value of `generate_series` may be null",
        "coalesce(:n, 0)",
    );
    refused(
        &series("0, 9, :m"),
        "E0407",
        "the step of `generate_series` may be null",
        "coalesce",
    );
    refused(
        &series("0, 9, 0"),
        "E0407",
        "step of `generate_series` must be positive",
        "step of 1 or more",
    );
    refused(
        &series("0, 9, -1"),
        "E0407",
        "must be positive",
        "order by g.value desc",
    );
    refused(
        &series("1, 1001"),
        "E0407",
        "more than 1000 values",
        "at most 1000 values",
    );
    assert_eq!(codes(&series("1, 1000")), [""; 0]);
    assert_eq!(codes(&series("1, 2001, 2")), ["E0407"]);
    assert_eq!(codes(&series("1, 2000, 2")), [""; 0]);
    assert_eq!(codes(&series("5, 1")), [""; 0]);
    refused(
        &series("0, case when is_staff() then 1 else 2 end"),
        "E0407",
        "reads a row",
        "literals, parameters and computations",
    );
    // Sa propre valeur n'existe pas encore.
    assert_eq!(codes(&series("0, g.value")), ["E0201"]);
    // Une colonne, un alias obligatoire.
    refused(
        &view("select g.n from generate_series(0, 9) g order by g.value limit 10"),
        "E0202",
        "`generate_series` has no column `n`",
        "g.value",
    );
    assert_eq!(
        codes(&view("select 1 as one from generate_series(0, 9) limit 10")),
        ["E0101"]
    );
    // Pas de `page`.
    refused(
        &view("select g.value from generate_series(0, 9) g order by g.value page 5"),
        "E0407",
        "pages over `generate_series`",
        "limit n",
    );
    // Première source seulement, jamais dans une sous-requête.
    refused(
        &view(
            "select s.id from services s join generate_series(0, 9) g on g.value = s.price where s.price = :n limit 10",
        ),
        "E0407",
        "only the first source",
        "from generate_series(0, 6) g join",
    );
    refused(
        &view(
            "select s.id from services s where s.price = :n and exists (select 1 from generate_series(0, 9) g where g.value = s.price) limit 10",
        ),
        "E0407",
        "not allowed in a subquery",
        "a series leads a view",
    );
    refused(
        &view(
            "select s.id, (select count(*) from generate_series(0, 9) g where g.value = s.price) as c from services s where s.price = :n limit 10",
        ),
        "E0407",
        "not allowed in a subquery",
        "a subquery reads tables",
    );
    // `scan` ne nomme pas une suite ni ce qu'elle joint.
    refused(
        &view(
            "select g.value from generate_series(0, 9) g join services s on s.price = g.value order by g.value limit 10 scan (services)",
        ),
        "E0406",
        "names a joined table",
        "starts from `generate_series`",
    );
    // Le nom est pris.
    refused(
        "table generate_series (id id primary key, value int not null);",
        "E0209",
        "not a table name",
        "another name",
    );
}

#[test]
fn a_series_in_an_action_reads_but_is_never_written() {
    let action = |body: &str| format!("action a(n int) as begin {body} end; policy a: is_staff();");
    let p = prog(&action(
        "insert into services (name, price) select 'S' || g.value, g.value * 100 from generate_series(1, :n) g;
         let evens = select count(*) from generate_series(1, :n) g where g.value % 2 = 0;
         let total = select coalesce(sum(g.value), 0) from generate_series(1, :n) g;
         return :evens as evens, :total as total;",
    ));
    let a = p.actions.iter().find(|a| a.name == "a").unwrap();
    assert!(matches!(&a.stmts[0], CStmt::InsertSelect { query, .. } if query.series.is_some()));
    assert!(
        matches!(&a.stmts[1], CStmt::LetSelect { query, .. } if query.series.as_ref().is_some_and(|g| g.filter.len() == 1))
    );
    // Trop de valeurs, à l'exécution : `overflow`.
    assert!(a.error_codes.iter().any(|c| c == "overflow"), "{:?}", a.error_codes);
    // Un `let` lit une valeur : sur une suite, un agrégat.
    refused(
        &action("let v = select g.value from generate_series(1, :n) g;"),
        "E0407",
        "must read an aggregate",
        "select count(*) from generate_series",
    );
    // Jamais la cible d'une écriture, ni dans un `check`.
    assert_eq!(
        codes(&action("update generate_series(1, 3) set value = 1 where value = 2;")),
        ["E0101"]
    );
    assert_eq!(
        codes(&action("delete from generate_series(1, 3) where value = 2;")),
        ["E0101"]
    );
    assert_eq!(
        codes(&action("insert into generate_series(1, 3) (value) values (1);")),
        ["E0101"]
    );
    refused(
        &action("check exists (select 1 from generate_series(1, :n) g where g.value = 3) else 'none';"),
        "E0407",
        "not allowed in a subquery, a policy or a `check`",
        "a series leads a view",
    );
}

// ---- Parcours déclaré ----

#[test]
fn a_catalogue_declares_its_scan_and_reads_a_deduced_index() {
    let p = prog(CATALOGUE);
    let v = &p.views[0];
    let step = &v.query.steps[0];
    assert!(step.unbounded && v.declared_scan());
    // L'index déduit sert l'égalité au littéral, puis le tri ; `id` le termine.
    let Access::Range {
        index,
        eq,
        eq_cols,
        lo,
        hi,
        prefix,
        at_most_one,
    } = &step.access
    else {
        panic!("{:?}", step.access);
    };
    let t = &p.schema.tables[step.table];
    let ix = &t.indexes[*index];
    let cols: Vec<&str> = ix.cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
    assert_eq!((cols, ix.unique), (vec!["active", "name"], false));
    assert_eq!(eq, &[CExpr::Const(lingot_check::ir::Value::Bool(true))]);
    assert_eq!(eq_cols.len(), 1);
    assert!(lo.is_none() && hi.is_none() && prefix.is_none() && !at_most_one);
    assert!(v.query.sort.is_empty() && step.on.is_empty());

    let e = explain(&p, "catalogue").unwrap();
    assert_eq!(
        e.plan,
        [
            "Policy public",
            "IndexRange services using i/services/active+name where active = true (declared scan)",
            "Limit 200"
        ]
    );
    assert!(e.declared_scan && !e.full_scan);
    // L'index sert le filtre et le tri : la lecture s'arrête à la limite.
    assert_eq!(e.rows_read_bound, Some(201));
    assert!(
        explain_json(&e).ends_with(",\"declared_scan\":true}"),
        "{}",
        explain_json(&e)
    );
    assert!(!explain_text(&e).contains("operator"), "{}", explain_text(&e));

    let entry = access(&p).into_iter().find(|a| a.name == "catalogue").unwrap();
    assert_eq!(entry.declared_scans, ["services using i/services/active+name"]);
    assert!(entry.scans.is_empty());
    assert!(
        access_text(&p).contains("view catalogue\n  policy: public\n  reads:  services\n  scans:  services using i/services/active+name (declared by `scan (...)`)\n"),
        "{}",
        access_text(&p)
    );
    assert!(
        access_json(&p).contains("{\"name\":\"catalogue\",\"kind\":\"view\",\"policy\":\"public\",\"reads\":[\"services\"],\"writes\":[],\"declared_scans\":[\"services using i/services/active+name\"],\"scope\":"),
        "{}",
        access_json(&p)
    );
}

#[test]
fn the_same_view_without_scan_is_still_a_full_scan() {
    let bare = CATALOGUE.replace(" scan (services)", "");
    assert_ne!(bare, CATALOGUE);
    refused(
        &bare,
        "E0401",
        "full scan of table `services`",
        "an equality with a literal alone does not bound the scan; or end the view with `scan (services)` if it really must read the whole table (a catalogue, an administration list)",
    );
    // L'égalité manquante est proposée d'abord.
    let fix = &errs(&bare)[0].2;
    assert!(
        fix.find("add an equality").unwrap() < fix.find("scan (services)").unwrap(),
        "{fix}"
    );
    let bare = ADMIN.replace(" scan (bookings)", "");
    refused(&bare, "E0401", "full scan of table `bookings`", "`scan (bookings)`");
    // Ni une sous-requête, ni une action, ni une vue `returns one` sans
    // agrégat ne se voient proposer `scan`.
    for source in [
        "view v() as select s.id from services s where s.id = 1 and exists (select 1 from bookings b where b.price > s.price) limit 10; policy v: public;",
        "view v() returns one as select s.id from services s where s.active = true; policy v: public;",
        "action a() as begin delete from services where active = false; end; policy a: is_staff() unscoped (services);",
        "action a() as begin let n = select count(*) from services s where s.active = true; return :n as n; end; policy a: is_staff();",
    ] {
        let got = errs(source);
        assert_eq!(got.iter().map(|e| e.0).collect::<Vec<_>>(), ["E0401"], "{source}");
        assert!(!got[0].2.contains("scan ("), "{source}\n{}", got[0].2);
    }
}

#[test]
fn a_paged_administration_list_scans_by_cursor() {
    let p = prog(ADMIN);
    let v = &p.views[0];
    assert!(v.paged() && v.declared_scan() && v.query.sort.is_empty());
    // La table filtrée est parcourue dans l'ordre du tri ; la jointure reste
    // une lecture par clé, et la recherche un filtre, que précède depuis le
    // 15 décembre 2026 une présélection par l'index de trigrammes.
    assert!(v.query.steps[0].unbounded && !v.query.steps[1].unbounded);
    assert!(matches!(&v.query.steps[0].access, Access::Range { eq, .. } if eq.is_empty()));
    assert!(matches!(v.query.steps[1].access, Access::Point { .. }));
    assert_eq!(v.query.steps[1].on.len(), 1);
    let e = explain(&p, "all_bookings").unwrap();
    let text = e.plan.join("\n");
    assert!(text.contains("IndexRange bookings using i/bookings/start~desc (declared scan)\n  Preselect by trigrams using i/bookings/tri(client), i/services/tri(name) then i/bookings/service_id: the rows that can match are read by id, in the order of the index, when they are few (at most 4096, fewer in a small table); else, or for an empty searched text, the range is read as written\nLookup PointGet services where id = bookings.service_id\n  Filter (:q is null or contains(lower(bookings.client), lower(:q)) or contains(lower(services.name), lower(:q)))\nLimit 20 per page, cursor on the index key"), "{text}");
    assert_eq!(e.rows_read_bound, None);
    assert!(explain_text(&e).contains("rows read at most: the whole table (declared scan)\n"));

    // Sans filtre, une page lit une page.
    let p =
        prog("view v() as select b.id from bookings b order by b.id page 20 scan (bookings); policy v: is_staff();");
    assert!(matches!(p.views[0].query.steps[0].access, Access::Scan));
    let e = explain(&p, "v").unwrap();
    assert!(
        e.plan
            .contains(&"FullScan bookings in primary key order (declared scan)".to_string()),
        "{:?}",
        e.plan
    );
    assert_eq!(e.rows_read_bound, Some(21));
    assert_eq!(access(&p)[0].declared_scans, ["bookings in primary key order"]);
    // Un agrégat sur toute la table, `returns one`.
    let p = prog(
        "view v() returns one as select count(*) as n from services s where s.active = true scan (services); policy v: public;",
    );
    assert!(p.views[0].declared_scan());
}

#[test]
fn a_scan_is_refused_when_useless_or_misplaced() {
    // Déjà bornée par une égalité : pas de `scan` de précaution.
    refused(
        "view v(staff_id id) as select b.id from bookings b where b.staff_id = :staff_id order by b.id limit 10 scan (bookings); policy v: is_staff();",
        "E0406",
        "`scan (bookings)` is useless: an equality already bounds table `bookings`",
        "remove `scan (...)`",
    );
    refused(
        "view v() as select s.id from staff s where s.user_id = session.user_id limit 1 scan (staff); policy v: authenticated;",
        "E0406",
        "useless",
        "remove",
    );
    // Bornée par une autre table, lue la première.
    refused(
        "view v(sid id) as select b.id from bookings b join services s on s.id = b.service_id where s.id = :sid order by b.id limit 10 scan (bookings); policy v: is_staff();",
        "E0406",
        "useless",
        "remove",
    );
    // Absente de la vue, jointe, dans une sous-requête, nommée deux fois.
    refused(
        "view v() as select s.id from services s order by s.id limit 10 scan (bookings); policy v: public;",
        "E0406",
        "`scan (bookings)` names a table that is not the first table of view `v`",
        "write `scan (services)`",
    );
    refused(
        "view v() as select s.id from services s order by s.id limit 10 scan (nope); policy v: public;",
        "E0406",
        "not the first table",
        "scan (services)",
    );
    refused(
        "view v(staff_id id) as select b.id from bookings b join services s on s.price = b.price where b.staff_id = :staff_id order by b.id limit 10 scan (services); policy v: is_staff();",
        "E0406",
        "`scan (services)` names a joined table",
        "a joined table and a subquery are always reached by an equality",
    );
    let got = codes(
        "view v() as select s.id from services s where exists (select 1 from bookings b where b.price > s.price) order by s.id limit 10 scan (services, bookings); policy v: public;",
    );
    assert!(got.contains(&"E0406"), "{got:?}");
    refused(
        "view v() as select s.id from services s order by s.id limit 10 scan (services, services); policy v: public;",
        "E0406",
        "named twice",
        "once",
    );
    // La table jointe sans égalité reste un parcours complet, `scan` ou non.
    let got = codes(
        "view v() as select s.id from services s join bookings b on b.price > s.price order by s.id limit 10 scan (services); policy v: public;",
    );
    assert_eq!(got, ["E0401"]);
    // `returns one` sans agrégat.
    refused(
        "view v() returns one as select s.id from services s where s.active = true scan (services); policy v: public;",
        "E0406",
        "`returns one` without aggregate",
        "select count(*) as total",
    );
    // Une unité `operator` en est déjà dispensée.
    refused(
        "view v() as select s.id from services s order by s.id limit 10 scan (services); policy v: operator;",
        "E0406",
        "view `v` is `operator`",
        "remove `scan (...)`",
    );
    // La dispense de l'opérateur reste dite comme telle.
    let p = prog("view v() as select s.id from services s order by s.id limit 10; policy v: operator;");
    let e = explain(&p, "v").unwrap();
    assert!(e.full_scan && !e.declared_scan && !p.views[0].declared_scan());
    let entry = &access(&p)[0];
    assert!(entry.declared_scans.is_empty() && entry.scans == ["services in primary key order"]);
    // `scan` vient en dernier, avec ses parenthèses.
    assert_eq!(
        codes("view v() as select s.id from services s order by s.id scan (services) limit 10; policy v: public;"),
        ["E0101"]
    );
    assert_eq!(
        codes("view v() as select s.id from services s order by s.id limit 10 scan services; policy v: public;"),
        ["E0101"]
    );
}

#[test]
fn only_a_view_declares_a_scan() {
    let fix = "only a view declares a scan";
    for (source, what) in [
        (
            "action a() as begin delete from services where active = false scan (services); end; policy a: is_staff() unscoped (services);",
            "a write",
        ),
        (
            "action a() as begin update services set price = 0 where active = false scan (services); end; policy a: is_staff() unscoped (services);",
            "a write",
        ),
        (
            "action a() as begin let n = select count(*) from services s where s.active = true scan (services); return :n as n; end; policy a: is_staff();",
            "a subquery, a `let` or an `insert ... select`",
        ),
        (
            "table archive (id id primary key, name text not null);
             action a() as begin insert into archive (name) select s.name from services s scan (services); end; policy a: is_staff();",
            "an `insert ... select`",
        ),
        (
            "view v() as select s.id from services s where s.id = 1 limit 1; policy v: exists (select 1 from staff x where x.id > 0 scan (staff));",
            "a subquery",
        ),
        (
            "predicate any_staff() as exists (select 1 from staff x scan (staff));",
            "a subquery",
        ),
        (
            "view v() as select s.id, array(select b.id from bookings b order by b.id limit 5 scan (bookings)) as bs from services s where s.id = 1 limit 1; policy v: public;",
            "a subquery",
        ),
    ] {
        let got = errs(source);
        let first = got.iter().find(|e| e.0 == "E0406").unwrap_or_else(|| panic!("{source}\n{got:#?}"));
        assert!(first.1.contains("`scan (...)` is not allowed in") && first.1.contains(what), "{source}\n{got:#?}");
        assert!(first.2.contains(fix), "{}", first.2);
    }
}

// ---- Recherche ----

#[test]
fn contains_is_a_condition_and_never_an_index_bound() {
    let p = prog("view v(staff_id id, q text) as select b.id, contains(b.client, :q) as hit from bookings b
        where b.staff_id = :staff_id and contains(lower(b.client), lower(:q)) order by b.id limit 10; policy v: is_staff();");
    let step = &p.views[0].query.steps[0];
    // L'égalité borne l'index ; la recherche filtre après la lecture.
    assert!(matches!(&step.access, Access::Range { eq, lo: None, hi: None, .. } if eq.len() == 1));
    assert!(matches!(&step.on[..], [CExpr::Contains(..)]));
    let text = plan(&p, "v");
    assert!(
        text.contains("Filter contains(lower(bookings.client), lower(:q))"),
        "{text}"
    );
    // Seule, elle ne borne rien.
    assert_eq!(
        codes(
            "view v(q text) as select b.id from bookings b where contains(b.client, :q) order by b.id limit 10; policy v: is_staff();"
        ),
        ["E0401"]
    );
    // Partout où une condition l'est : règle, `check`, `case`, `filter`.
    prog("action a(code text) as begin check not contains(:code, ' ') else 'no_space'; return case when contains(:code, '-') then 1 else 0 end as dashed; end; policy a: authenticated;
          view v(staff_id id, q text) returns one as select count(*) filter (where contains(b.client, :q)) as n from bookings b where b.staff_id = :staff_id; policy v: is_staff();
          predicate named(q text) as exists (select 1 from staff s where s.user_id = session.user_id) and contains(:q, 'a');
          view w(q text) as select s.id from services s where s.id = 1 limit 1; policy w: named(:q);");
}

#[test]
fn contains_takes_two_texts() {
    let view = |cond: &str| {
        format!(
            "view v(staff_id id, q text = null, n int = 0) as select b.id from bookings b where b.staff_id = :staff_id and {cond} order by b.id limit 10; policy v: is_staff();"
        )
    };
    assert_eq!(codes(&view("contains(b.client, :q)")), [""; 0]);
    refused(
        &view("contains(b.client)"),
        "E0204",
        "`contains` takes 2 argument(s), found 1",
        "contains(text, pattern)",
    );
    refused(
        &view("contains(b.price, 'x')"),
        "E0205",
        "first argument of `contains`: expected `text`, found `int`",
        "text",
    );
    refused(
        &view("contains(b.client, :n)"),
        "E0205",
        "second argument of `contains`: expected `text`, found `int`",
        "text",
    );
    refused(
        &view("contains(b.client, null)"),
        "E0205",
        "second argument of `contains`: expected `text`, found `null`",
        "text",
    );
    refused(
        &view("contains(b.client, :q) = 'x'"),
        "E0205",
        "cannot compare `bool` with `text`",
        "same type",
    );
    // `like` n'existe toujours pas ; le nom est réservé.
    assert_eq!(codes(&view("b.client like :q")), ["E0110"]);
    let got = codes("predicate contains(q text) as exists (select 1 from staff s where s.user_id = session.user_id);");
    assert_eq!(got.len(), 1, "{got:?}");
}
