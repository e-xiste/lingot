//! Forme des réponses de l'API : objets imbriqués par alias pointé
//! (`as objet.clé`) et suite `generate_series` dans `array(...)`. Ce que la
//! vérification accepte, refuse et prépare pour le rendu.

use lingot_check::ir::{API_ERROR_CODES, ApiReturns, CExpr, Field, Program, RetSrc, Src, Ty};
use lingot_check::report::explain;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n";

const BASE: &str = "
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table services (id id primary key, name text not null, price int not null, active bool not null default true);
table bookings (
  id id primary key,
  staff_id id not null references staff(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  client_id id references auth_user(id) on delete cascade,
  start timestamp not null,
  duration_min int not null
);
predicate is_staff() as exists (select 1 from staff s where s.user_id = session.user_id);
page \"/login\" () render \"login.html\";
";

fn src(extra: &str, templates: &[(&str, &str)]) -> SourceSet {
    let mut all = vec![("login.html".to_string(), "<p>login</p>".to_string())];
    all.extend(templates.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: all,
        ..Default::default()
    }
}

/// (code, message, correction) de chaque erreur ; chacune a sa correction.
fn errs_with(extra: &str, templates: &[(&str, &str)]) -> Vec<(&'static str, String, String)> {
    let res = check(&src(extra, templates));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

fn prog_with(extra: &str, templates: &[(&str, &str)]) -> Program {
    let res = check(&src(extra, templates));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn prog(extra: &str) -> Program {
    prog_with(extra, &[])
}

/// L'unique erreur d'une source, qui doit porter ce code et ces mots.
fn refused_with(extra: &str, templates: &[(&str, &str)], code: &str, message: &str, fix: &str) {
    let got = errs_with(extra, templates);
    assert_eq!(got.len(), 1, "{extra}\n{got:#?}");
    assert_eq!(got[0].0, code, "{extra}\n{got:#?}");
    assert!(got[0].1.contains(message), "{extra}\n{got:#?}");
    assert!(got[0].2.contains(fix), "{extra}\n{got:#?}");
}

fn refused(extra: &str, code: &str, message: &str, fix: &str) {
    refused_with(extra, &[], code, message, fix);
}

/// Une vue de liste sur `bookings` jointe à `services`, bornée par `staff_id`.
fn listing(select: &str, tail: &str) -> String {
    format!(
        "view v(staff_id id) as select {select} from bookings b join services s on s.id = b.service_id left join auth_user u on u.id = b.client_id where b.staff_id = :staff_id {tail}; policy v: is_staff();"
    )
}

/// Forme d'une projection : `nom` ou `objet.clé`, et sur la première clé de
/// chaque objet les rangs de toutes.
fn shape(fields: &[Field]) -> Vec<(String, Vec<usize>)> {
    fields
        .iter()
        .map(|f| match &f.object {
            Some(o) => (format!("{}.{}", o.name, f.name), o.keys.clone()),
            None => (f.name.clone(), Vec::new()),
        })
        .collect()
}

fn named(pairs: &[(&str, &[usize])]) -> Vec<(String, Vec<usize>)> {
    pairs.iter().map(|(n, k)| (n.to_string(), k.to_vec())).collect()
}

// ---- Alias pointé ----

#[test]
fn a_dotted_alias_prepares_a_nested_object_and_keeps_rows_flat() {
    // Les clés d'un objet n'ont pas à se suivre : l'objet prend la place de
    // sa première clé, ses clés suivent l'ordre du `select`.
    let p = prog(&listing(
        "b.id, s.id as service.id, u.id as client.id, s.name as service.name, b.start, u.email as client.email",
        "order by b.start, b.id page 20",
    ));
    let v = &p.views[0];
    assert_eq!(
        shape(&v.out),
        named(&[
            ("id", &[]),
            ("service.id", &[1, 3]),
            ("client.id", &[2, 5]),
            ("service.name", &[]),
            ("start", &[]),
            ("client.email", &[]),
        ])
    );
    // Une valeur par colonne : la ligne n'est pas imbriquée.
    assert_eq!(v.query.project.len(), 6);
    // Toutes les formes de vue.
    prog(&listing(
        "b.id, s.id as service.id, s.name as service.name",
        "order by b.id limit 50",
    ));
    prog(
        "view one(id id) returns one as select b.id, s.id as service.id, s.name as service.name
           from bookings b join services s on s.id = b.service_id where b.id = :id;
         policy one: is_staff();",
    );
    // `rows` et `next_cursor` nomment un objet sans gêne : ils sont dans une ligne.
    prog(&listing(
        "b.id, s.id as rows.id, s.name as next_cursor.name",
        "order by b.id page 5",
    ));
    // Un agrégat dans un objet, trié par son alias pointé.
    let p = prog(
        "view totals(staff_id id) as select b.service_id, count(*) as stats.n, coalesce(sum(b.duration_min), 0) as stats.minutes
           from bookings b where b.staff_id = :staff_id group by b.service_id order by stats.minutes desc, b.service_id limit 10;
         policy totals: is_staff();",
    );
    assert_eq!(
        shape(&p.views[0].out),
        named(&[("service_id", &[]), ("stats.n", &[1, 2]), ("stats.minutes", &[])])
    );
    assert_eq!(p.views[0].query.sort.len(), 2);
}

#[test]
fn a_dotted_alias_sorts_like_any_alias() {
    // `order by service.name` : la colonne projetée, ici celle d'une table
    // jointe ; tri en mémoire, donc `limit`.
    let p = prog(&listing(
        "b.id, s.id as service.id, s.name as service.name",
        "order by service.name desc, b.id limit 50",
    ));
    let q = &p.views[0].query;
    assert_eq!(q.sort.len(), 2);
    assert_eq!(q.sort[0].expr, q.project[2]);
    assert!(q.sort[0].desc);
    // Une clé de la table filtrée : l'index sert le tri, la vue se pagine.
    let p = prog(&listing(
        "b.id, b.start as slot.start, s.name as slot.service",
        "order by slot.start, b.id page 20",
    ));
    assert!(p.views[0].query.sort.is_empty() && p.views[0].paged());
    // Un objet inconnu n'est ni un alias de table ni un alias pointé.
    refused(
        &listing("b.id, s.name as service.name", "order by nope.name, b.id limit 5"),
        "E0201",
        "nope",
        "",
    );
    // Une clé d'objet ne se cite pas sans son objet.
    let got = errs_with(
        &listing("b.id, s.name as service.label", "order by label, b.id limit 5"),
        &[],
    );
    assert_eq!(got.len(), 1, "{got:#?}");
}

#[test]
fn a_dotted_alias_is_allowed_in_an_array() {
    let p = prog(
        "view staff_day(staff_id id) returns one as
           select t.id, array(select b.id, s.id as service.id, s.name as service.name
                              from bookings b join services s on s.id = b.service_id
                              where b.staff_id = t.id order by b.start, b.id limit 50) as bookings
           from staff t where t.id = :staff_id;
         policy staff_day: is_staff();",
    );
    let Ty::List(inner) = &p.views[0].out[1].ty else {
        panic!("{:?}", p.views[0].out)
    };
    assert_eq!(
        shape(inner),
        named(&[("id", &[]), ("service.id", &[1, 2]), ("service.name", &[])])
    );
}

#[test]
fn names_inside_a_projection_stay_unambiguous() {
    // Un seul niveau.
    refused(
        &listing("b.id, s.name as service.info.name", "limit 5"),
        "E0220",
        "one level",
        "as service.info_<key>",
    );
    // Deux fois la même clé.
    refused(
        &listing("b.id, s.id as service.id, s.price as service.id", "limit 5"),
        "E0207",
        "nested object `service` has two keys named `id`",
        "as service.other_id",
    );
    // Un nom d'objet égal à un alias simple, dans un ordre ou dans l'autre.
    for select in [
        "b.id, s.name as service, s.id as service.id",
        "b.id, s.id as service.id, s.name as service",
        "b.id, s.id as service.id, s.price as service.price, s.name as service",
        "b.service_id, s.name as service_id.name",
    ] {
        refused(
            &listing(select, "limit 5"),
            "E0207",
            "names both a selected column and a nested object",
            "_info.<key>",
        );
    }
    // La même clé dans deux objets, ou une clé du nom d'une colonne : permis.
    prog(&listing("b.id, s.id as service.id, u.id as client.id", "limit 5"));
    // Un objet ne porte pas le nom d'un alias de table : `s.name` resterait
    // ambigu dans `order by`.
    refused(
        &listing("b.id, s.name as s.name", "limit 5"),
        "E0220",
        "has the name of the table alias `s`",
        "as s_info.name",
    );
    // Mots réservés : refusés comme tout alias.
    assert_eq!(
        errs_with(&listing("b.id, s.name as select.name", "limit 5"), &[])[0].0,
        "E0101"
    );
    assert_eq!(
        errs_with(&listing("b.id, s.name as service.from", "limit 5"), &[])[0].0,
        "E0101"
    );
}

#[test]
fn a_dotted_alias_is_refused_outside_a_view_projection() {
    let action = |body: &str| format!("action a(staff_id id) as begin {body} end; policy a: is_staff();");
    // `insert ... select`.
    refused(
        &action(
            "insert into services (name, price) select s.name as copy.name, s.price from services s join bookings b on b.service_id = s.id where b.staff_id = :staff_id;",
        ),
        "E0220",
        "dotted alias `copy.name` is not allowed in `insert ... select`",
        "as copy_name",
    );
    // `let` : aucune forme de `as`.
    let got = errs_with(
        &action("let n = select s.name as service.name from services s where s.id = :staff_id; return :n as n;"),
        &[],
    );
    assert_eq!(got.len(), 1, "{got:#?}");
    assert_eq!(got[0].0, "E0216", "{got:#?}");
    assert!(got[0].2.contains("without `as`"), "{got:#?}");
    // `return`.
    refused(
        &action("return :staff_id as staff.id;"),
        "E0220",
        "`return` gives flat values",
        "as staff_id",
    );
    // Sous-requête scalaire.
    refused(
        &listing(
            "b.id, (select count(*) as stats.n from bookings x where x.service_id = s.id) as n",
            "limit 5",
        ),
        "E0220",
        "not allowed in `(select <aggregate> ...)`",
        "as stats_n",
    );
    // `exists`, dans une vue, une règle ou un prédicat.
    refused(
        &listing(
            "b.id",
            "and exists (select x.id as other.id from bookings x where x.service_id = s.id) limit 5",
        ),
        "E0220",
        "not allowed in `exists (...)`",
        "as other_id",
    );
    refused(
        "predicate p() as exists (select s.id as me.id from staff s where s.user_id = session.user_id);",
        "E0220",
        "not allowed in `exists (...)`",
        "one word",
    );
}

#[test]
fn templates_read_the_keys_of_a_nested_object() {
    let app = format!(
        "{}
         view one(id id) returns one as select b.id, s.name as service.name, s.price as service.price,
             array(select x.id, t.user_id as staff.user from bookings x join staff t on t.id = x.staff_id
                   where x.service_id = s.id order by x.id limit 5) as others
           from bookings b join services s on s.id = b.service_id where b.id = :id;
         policy one: is_staff();
         page \"/b/{{id}}\" (id id, staff_id id) load list = v(staff_id => :staff_id) load one = one(id => :id) render \"b.html\";",
        listing(
            "b.id, s.id as service.id, s.name as service.name, s.name as label",
            "order by b.id limit 5"
        )
    );
    let page = "{{#each list.rows as b}}<a href=\"/s/{{b.service.id}}\">{{b.service.name}} {{b.label}}</a>{{/each}}\
                <h1>{{one.service.name}}</h1>{{#if one.service.price == 0}}free{{/if}}\
                {{#each one.others as o}}{{o.staff.user}}{{/each}}";
    let p = prog_with(&app, &[("b.html", page)]);
    // Le chemin pointé désigne la colonne de la ligne plate.
    let mut found = Vec::new();
    fn walk(ops: &[lingot_check::ir::Op], found: &mut Vec<Src>) {
        for op in ops {
            match op {
                lingot_check::ir::Op::Out { src, .. } => found.push(src.clone()),
                lingot_check::ir::Op::Each { body, .. } => walk(body, found),
                _ => {}
            }
        }
    }
    walk(
        &p.pages.iter().find(|x| x.path == "/b/{id}").unwrap().template,
        &mut found,
    );
    assert_eq!(
        found,
        [
            Src::VarField { var: 0, field: 1 },
            Src::VarField { var: 0, field: 2 },
            Src::VarField { var: 0, field: 3 },
            Src::LoadField { load: 1, field: 1 },
            Src::VarField { var: 1, field: 1 },
        ]
    );
    // L'objet seul ne s'affiche pas, ni comme valeur ni comme liste.
    let bad = |tpl: &str, message: &str, fix: &str| {
        refused_with(&app, &[("b.html", tpl)], "E0505", message, fix);
    };
    bad(
        "{{#each list.rows as b}}{{b.service}}{{/each}}",
        "`b.service` is a nested object and cannot be printed",
        "service.id, service.name (for example `{{b.service.id}}`)",
    );
    bad(
        "{{one.service}}",
        "`one.service` is a nested object",
        "{{one.service.name}}",
    );
    bad(
        "{{#each one.service as s}}x{{/each}}",
        "`one.service` is a nested object",
        "one.service.name",
    );
    // Un chemin inconnu reste une erreur, et la liste dit les chemins entiers.
    bad(
        "{{#each list.rows as b}}{{b.service.price}}{{/each}}",
        "`b` has no field `service.price`",
        "fields of `b`: id, service.id, service.name, label",
    );
    bad("{{one.client.id}}", "`one` has no field `client.id`", "service.price");
    // Une clé ne se lit pas sans son objet, ni un champ simple comme un objet.
    bad(
        "{{#each list.rows as b}}{{b.name}}{{/each}}",
        "`b` has no field `name`",
        "service.name",
    );
    bad(
        "{{#each list.rows as b}}{{b.label.name}}{{/each}}",
        "`b` has no field `label.name`",
        "label",
    );
    bad(
        "{{one.service.name.x}}",
        "`one.service.name.x` is not a value",
        "one.<field>",
    );
}

// ---- Suite dans `array(...)` ----

const SLOTS: &str = "view service_slots(service_id id, staff_id id, day date) returns one as
  select s.id, array(select :day + interval '9 hours' + g.value * interval '15 minutes' as starts_at
               from generate_series(0, 35) g
               where :day + interval '9 hours' + g.value * interval '15 minutes' + s.price * interval '1 minute'
                       <= :day + interval '18 hours'
                 and not exists (select 1 from bookings b
                   where b.staff_id = :staff_id
                     and b.start < :day + interval '9 hours' + g.value * interval '15 minutes' + s.price * interval '1 minute'
                     and b.start > :day + interval '9 hours' + g.value * interval '15 minutes' - interval '4 hours'
                     and b.start + b.duration_min * interval '1 minute' > :day + interval '9 hours' + g.value * interval '15 minutes')
               order by g.value limit 36) as slots
  from services s where s.id = :service_id and s.active = true;
policy service_slots: public;";

fn slots(sub: &str) -> String {
    format!(
        "view v(service_id id, n int, m int = null) returns one as select s.id, array({sub}) as slots from services s where s.id = :service_id; policy v: public;"
    )
}

#[test]
fn a_series_leads_the_subquery_of_an_array() {
    let p = prog(SLOTS);
    let v = &p.views[0];
    assert!(v.returns_one);
    let CExpr::Array(sub) = &v.query.project[1] else {
        panic!("{:?}", v.query.project)
    };
    let g = sub.series.as_ref().expect("series");
    // Les deux conditions lisent la suite : filtrées valeur par valeur. La
    // sous-requête n'a aucune table à elle, et la suite sert son tri.
    assert_eq!((g.filter.len(), sub.steps.len(), sub.sort.len()), (2, 0, 0));
    assert_eq!(sub.limit, Some(36));
    // Une seule colonne : toujours une liste d'objets à une clé.
    assert!(matches!(&v.out[1].ty, Ty::List(f) if f.len() == 1 && f[0].name == "starts_at"));
    let plan = explain(&p, "service_slots").unwrap().plan.join("\n");
    assert!(plan.contains("Series generate_series(0, 35)"), "{plan}");

    // Bornes : paramètres et calculs ; aucune égalité avec la ligne exigée.
    prog(&slots(
        "select g.value as v from generate_series(1, :n, 2) g order by g.value desc limit 100",
    ));
    // Le `where` lit la ligne externe, les paramètres et `g.value`.
    prog(&slots(
        "select g.value as v from generate_series(0, 9) g where g.value * 100 < s.price and g.value <> :n order by g.value limit 10",
    ));
    // Une table jointe à la suite reste bornée par une égalité.
    prog(&slots(
        "select g.value as v, x.name from generate_series(0, 9) g join services x on x.price = g.value order by g.value limit 10",
    ));
    // Une suite dans la vue et une autre dans son `array`.
    prog(
        "view grid(n int) as select g.value as row, array(select h.value as col from generate_series(1, :n) h where h.value <= g.value order by h.value limit 10) as cols
           from generate_series(1, 3) g order by g.value limit 3;
         policy grid: public;",
    );
}

#[test]
fn an_array_over_a_series_keeps_the_rules_of_arrays_and_series() {
    // Tri et `limit` ≤ 100 obligatoires.
    refused(
        &slots("select g.value as v from generate_series(0, 9) g limit 10"),
        "E0404",
        "needs an `order by`",
        "order by",
    );
    refused(
        &slots("select g.value as v from generate_series(0, 9) g order by g.value"),
        "E0404",
        "needs a `limit` of at most 100",
        "limit",
    );
    refused(
        &slots("select g.value as v from generate_series(0, 999) g order by g.value limit 101"),
        "E0404",
        "limit 101 is out of range",
        "between 1 and 100",
    );
    refused(
        &slots("select count(*) as n from generate_series(0, 9) g order by g.value limit 10"),
        "E0404",
        "cannot aggregate",
        "drop `array`",
    );
    // Les bornes ne lisent pas la ligne externe, ni rien de nul.
    refused(
        &slots("select g.value as v from generate_series(0, s.price) g order by g.value limit 10"),
        "E0407",
        "the last value of `generate_series` reads a row",
        "literals, parameters and computations",
    );
    refused(
        &slots("select g.value as v from generate_series(0, :m) g order by g.value limit 10"),
        "E0407",
        "may be null",
        "coalesce",
    );
    refused(
        &slots("select g.value as v from generate_series(1, 5000) g order by g.value limit 10"),
        "E0407",
        "more than 1000 values",
        "narrow the bounds",
    );
    // Une table jointe sans égalité : parcours complet.
    refused(
        &slots(
            "select g.value as v, x.name from generate_series(0, 9) g join services x on x.price > g.value order by g.value limit 10",
        ),
        "E0401",
        "full scan of table `services`",
        "equality",
    );
    // Première source seulement.
    refused(
        &slots(
            "select x.id from services x join generate_series(0, 9) g on g.value = x.price where x.id = s.id order by x.id limit 10",
        ),
        "E0407",
        "only the first source",
        "generate_series",
    );
    // Toujours refusée dans `exists`, une sous-requête scalaire, une règle.
    refused(
        &slots(
            "select x.id from services x where x.id = s.id and exists (select 1 from generate_series(0, 9) g where g.value = x.price) order by x.id limit 10",
        ),
        "E0407",
        "not allowed in a subquery",
        "array(select ... from generate_series(a, b) g",
    );
    refused(
        "view v(service_id id) returns one as select s.id, (select count(*) from generate_series(0, 9) g where g.value = s.price) as n from services s where s.id = :service_id; policy v: public;",
        "E0407",
        "not allowed in a subquery other than `array(...)`",
        "apart from `array(...)`",
    );
    refused(
        "view v(n int) as select s.id from services s where s.price = :n limit 5;
         policy v: exists (select 1 from generate_series(0, 9) g join staff t on t.id = g.value where t.user_id = session.user_id);",
        "E0407",
        "not allowed in a subquery, a policy or a `check`",
        "a series leads a view",
    );
    // Un tableau sans suite exige toujours son égalité avec la ligne.
    refused(
        &slots("select x.id from services x where x.price = :n order by x.id limit 10"),
        "E0404",
        "not correlated with the outer row",
        "x.parent_id = p.id",
    );
}

// ---- Taille de page choisie par l'appelant : `page n max m` ----

const AGENDA_PAGE: &str = "page \"/agenda/{staff_id}\" (staff_id id, cursor text = null, limit int = null)
  load a = v(staff_id => :staff_id, cursor => :cursor, limit => :limit) render \"agenda.html\";";
const AGENDA_HTML: (&str, &str) = (
    "agenda.html",
    "{{#each a.rows as b}}<i>{{b.id}}</i>{{/each}}<p>{{a.next_cursor}} {{params.limit}}</p>",
);

#[test]
fn a_page_size_with_max_lets_the_caller_choose_it() {
    let p = prog_with(
        &format!(
            "{}\n{AGENDA_PAGE}",
            listing("b.id, b.start", "order by b.start, b.id page 50 max 100")
        ),
        &[AGENDA_HTML],
    );
    let v = &p.views[0];
    assert_eq!(
        (v.query.page, v.query.page_max, v.page_max()),
        (Some(50), Some(100), Some(100))
    );
    // `limit` n'est pas un paramètre déclaré de la vue.
    assert_eq!(v.params.len(), 1);
    // La page le transmet comme le curseur : rang de son paramètre.
    let load = &p.pages.iter().find(|x| x.path.starts_with("/agenda")).unwrap().loads[0];
    assert_eq!((load.cursor, load.limit), (Some(1), Some(2)));
    // `explain` affiche la borne, et borne la lecture par la plus grande page.
    let plan = explain(&p, "v").unwrap();
    assert!(
        plan.plan
            .iter()
            .any(|l| l.trim() == "Limit 50 per page, at most 100 (`limit`), cursor on the index key"),
        "{:#?}",
        plan.plan
    );

    // Sans `max` : rien ne change.
    let p = prog(&listing("b.id, b.start", "order by b.start, b.id page 50"));
    assert_eq!((p.views[0].query.page, p.views[0].page_max()), (Some(50), None));
    let plan = explain(&p, "v").unwrap();
    assert!(
        plan.plan
            .iter()
            .any(|l| l.trim() == "Limit 50 per page, cursor on the index key"),
        "{:#?}",
        plan.plan
    );
    // `max` égal à la taille, et la plus grande borne.
    prog(&listing("b.id", "order by b.start, b.id page 50 max 50"));
    prog(&listing("b.id", "order by b.start, b.id page 1 max 1000"));
    // Une page peut omettre `limit` : la taille par défaut.
    let p = prog_with(
        &format!(
            "{}\npage \"/agenda/{{staff_id}}\" (staff_id id) load a = v(staff_id => :staff_id) render \"agenda.html\";",
            listing("b.id", "order by b.start, b.id page 50 max 100")
        ),
        &[("agenda.html", "{{#each a.rows as b}}<i>{{b.id}}</i>{{/each}}")],
    );
    assert_eq!(
        p.pages.iter().find(|x| x.path.starts_with("/agenda")).unwrap().loads[0].limit,
        None
    );
}

#[test]
fn the_bounds_of_a_page_size_are_checked() {
    refused(
        &listing("b.id", "order by b.start, b.id page 50 max 20"),
        "E0402",
        "maximum page size 20 is out of range",
        "between 50 (the default size) and 1000",
    );
    refused(
        &listing("b.id", "order by b.start, b.id page 50 max 1001"),
        "E0402",
        "maximum page size 1001 is out of range",
        "between 50 (the default size) and 1000",
    );
    // `max` appartient à `page` : ni à `limit`, ni seul.
    refused(
        &listing("b.id", "order by b.start, b.id limit 50 max 100"),
        "E0101",
        "unexpected `max`",
        "`max` follows a page size only",
    );
    // Une vue `page n max m` reçoit `limit` d'office : elle ne le déclare
    // pas. Ailleurs, un paramètre peut porter ce nom réservé.
    refused(
        "view v(staff_id id, limit int = null) as select b.id from bookings b where b.staff_id = :staff_id order by b.start, b.id page 50 max 100; policy v: is_staff();",
        "E0207",
        "parameter name `limit` is reserved here",
        "receives `limit` implicitly",
    );
    prog("action a(limit int) as begin return :limit as n; end; policy a: authenticated;");
}

#[test]
fn limit_is_passed_only_to_a_view_with_max_and_only_from_an_int_parameter() {
    let page = |params: &str, arg: &str| {
        format!(
            "page \"/agenda/{{staff_id}}\" (staff_id id{params}) load a = v(staff_id => :staff_id{arg}) render \"agenda.html\";"
        )
    };
    let html: &[(&str, &str)] = &[("agenda.html", "{{#each a.rows as b}}<i>{{b.id}}</i>{{/each}}")];
    let sized = listing("b.id", "order by b.start, b.id page 50 max 100");
    // Sans `max`, la vue ne reçoit pas `limit`.
    refused_with(
        &format!(
            "{}\n{}",
            listing("b.id", "order by b.start, b.id page 50"),
            page(", limit int = null", ", limit => :limit")
        ),
        html,
        "E0212",
        "view `v` takes no `limit`: its page size is fixed",
        "page n max m",
    );
    refused_with(
        &format!(
            "{}\n{}",
            listing("b.id", "order by b.start, b.id limit 50"),
            page(", limit int = null", ", limit => :limit")
        ),
        html,
        "E0212",
        "view `v` takes no `limit`",
        "is not paged",
    );
    // La valeur vient d'un paramètre `int` de la page.
    // Un littéral (retour de Notes v0.4, 30 décembre 2026) : la correction
    // en fait le défaut du paramètre, et cette forme compile.
    refused_with(
        &format!("{sized}\n{}", page("", ", limit => 10")),
        html,
        "E0212",
        "`limit` must be a page parameter, not a literal",
        "declare `limit int = 10` on the page and pass `limit => :limit`",
    );
    prog_with(
        &format!("{sized}\n{}", page(", limit int = 10", ", limit => :limit")),
        html,
    );
    refused_with(
        &format!("{sized}\n{}", page("", ", limit => 'x'")),
        html,
        "E0212",
        "`limit` must be a page parameter",
        "declare `limit int = null` on the page and pass `limit => :limit`",
    );
    refused_with(
        &format!("{sized}\n{}", page(", limit text = null", ", limit => :limit")),
        html,
        "E0212",
        "`limit` must come from a page parameter of type `int`",
        "a value from 1 to 100",
    );
    refused_with(
        &format!(
            "{sized}\n{}",
            page(", limit int = null", ", limit => :limit, limit => :limit")
        ),
        html,
        "E0207",
        "argument `limit` is given twice",
        "once",
    );
    // Un argument inconnu nomme ce que la vue reçoit.
    refused_with(
        &format!("{sized}\n{}", page("", ", size => 3")),
        html,
        "E0212",
        "view `v` has no parameter `size`",
        "staff_id, cursor, limit",
    );
}

// ---- Conditions d'entrée d'une vue : `check ... else 'code'` ----

/// Une vue `returns one` à conditions d'entrée.
fn checked(checks: &str) -> String {
    format!(
        "view v(staff_id id, day date, n int = null) returns one as {checks}
           select count(*) as total from bookings b where b.staff_id = :staff_id;
         policy v: is_staff();"
    )
}

#[test]
fn a_view_checks_its_parameters_before_its_select() {
    let p = prog(&checked(
        "check :day between today() and today() + 60 else 'day_out_of_range'
         check exists (select 1 from staff s where s.id = :staff_id) else 'unknown_staff' status 404
         check :n > 0 and is_staff() and now() > '2020-01-01T00:00:00Z' and session.user_id is not null else 'bad_n' status 422",
    ));
    let v = &p.views[0];
    let got: Vec<(&str, u16)> = v.checks.iter().map(|k| (k.code.as_str(), k.status)).collect();
    assert_eq!(got, [("day_out_of_range", 400), ("unknown_staff", 404), ("bad_n", 422)]);
    assert_eq!(
        (
            v.status_of("unknown_staff"),
            v.status_of("bad_n"),
            v.status_of("overflow")
        ),
        (404, 422, 400)
    );
    // `explain` : la règle, puis chaque condition avec son code et son statut.
    let plan = explain(&p, "v").unwrap().plan;
    let at = |needle: &str| {
        plan.iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {plan:#?}"))
    };
    assert_eq!(
        plan[at("'day_out_of_range'")],
        "Check :day between today() and today() + 60 else 'day_out_of_range' status 400"
    );
    assert!(plan[at("'unknown_staff'")].ends_with("else 'unknown_staff' status 404"));
    assert!(at("Policy") < at("'day_out_of_range'") && at("'day_out_of_range'") < at("'unknown_staff'"));
    assert!(at("'bad_n'") < at("bookings"));

    // Sans condition : une liste vide. Vue paginée ou à `limit` : admis.
    assert!(prog(&checked("")).views[0].checks.is_empty());
    let p = prog(
        "view v(staff_id id, n int) as check :n > 0 else 'bad_n'
           select b.id from bookings b where b.staff_id = :staff_id order by b.start, b.id page 20 max 40;
         policy v: is_staff();",
    );
    assert_eq!((p.views[0].checks.len(), p.views[0].page_max()), (1, Some(40)));
    // Le même code deux fois, avec le même statut.
    prog(&checked(
        "check :n > 0 else 'bad_n' status 422 check :n < 10 else 'bad_n' status 422",
    ));
    // Huit conditions au plus.
    let many = |k: usize| checked(&"check :n > 0 else 'bad_n' ".repeat(k));
    assert_eq!(prog(&many(8)).views[0].checks.len(), 8);
    refused(&many(9), "E0221", "view `v` has 9 `check`, more than 8", "at most 8");
}

#[test]
fn a_view_check_reads_no_row_of_the_view_and_keeps_the_rules_of_a_check() {
    // Ni colonne de la vue, ni agrégat, ni suite.
    refused(&checked("check b.staff_id = :staff_id else 'bad'"), "E0201", "b", "");
    refused(&checked("check count(*) > 0 else 'bad'"), "E0214", "", "");
    refused(
        &checked("check exists (select 1 from generate_series(1, 3) g where g.value = :n) else 'bad'"),
        "E0407",
        "not allowed in a subquery, a policy or a `check`",
        "a series leads a view",
    );
    // Un `exists` est borné comme partout.
    refused(
        &checked("check exists (select 1 from services s where s.active = true) else 'bad'"),
        "E0401",
        "full scan of table `services`",
        "",
    );
    // Une condition, pas une valeur.
    refused(
        &checked("check :n else 'bad'"),
        "E0205",
        "`check` condition must be a boolean",
        "condition",
    );
    refused(&checked("check :nope > 0 else 'bad'"), "E0203", "nope", "");
    // Forme du code, comme dans une action.
    refused(
        &checked("check :n > 0 else 'Bad-N'"),
        "E0221",
        "error code 'Bad-N' is not an identifier",
        "lowercase letters, digits and `_`",
    );
    refused(
        &checked("check :n > 0 else ''"),
        "E0221",
        "error code '' is not an identifier",
        "lowercase",
    );
    // Un code, un statut.
    refused(
        &checked("check :n > 0 else 'bad_n' check :n < 10 else 'bad_n' status 422"),
        "E0221",
        "error code 'bad_n' has two statuses in this view: 400 and 422",
        "status 422",
    );
    // Statuts d'un `check` : ceux d'une action.
    refused(
        &checked("check :n > 0 else 'bad_n' status 500"),
        "E0101",
        "status 500 is not a status a `check` can give",
        "400 (the default), 403, 404, 409 or 422",
    );
    // Pas de `;` entre les conditions, et jamais après le `select`.
    refused(
        &checked("check :n > 0 else 'bad_n';"),
        "E0101",
        "",
        "the `check` of a view takes no `;`",
    );
    refused(
        "view v(staff_id id, n int) returns one as select count(*) as total from bookings b where b.staff_id = :staff_id check :n > 0 else 'bad_n'; policy v: is_staff();",
        "E0101",
        "",
        "",
    );
    // Un prédicat n'a pas de `check`.
    refused(
        "predicate p(n int) as check :n > 0 else 'bad_n' :n > 0;",
        "E0101",
        "unexpected `check`",
        "a predicate is one condition and has no `check`",
    );
}

// ---- Réponse d'une action exposée par une vue : `returns <vue>(...)` ----

/// Une action qui rend `id`, une vue `returns one` à objet imbriqué, et
/// l'`expose` à vérifier.
fn answered(expose: &str) -> String {
    format!(
        "view booking(id id, wide bool = false) returns one as
           select b.id, s.id as service.id, s.name as service.name
           from bookings b join services s on s.id = b.service_id where b.id = :id;
         policy booking: is_staff();
         action book(staff_id id, service_id id, start timestamp, note text = null) as
         begin
           let id = insert into bookings (staff_id, service_id, start, duration_min)
             values (:staff_id, :service_id, :start, 30) returning id;
           return :id as id, :staff_id as staff;
         end;
         policy book: is_staff();
         {expose}"
    )
}

#[test]
fn an_exposed_action_answers_with_a_returns_one_view() {
    let p = prog(&answered(
        "expose action book as post \"/api/bookings\" status 201 returns booking(id => id);",
    ));
    let api = &p.apis[0];
    assert_eq!(api.status, 201);
    // `id` : première valeur du `return` ; `wide` omis : défaut de la vue.
    assert_eq!(
        api.returns,
        Some(ApiReturns {
            view: 0,
            args: vec![RetSrc::Value(0), RetSrc::Default],
        })
    );
    // Un paramètre de l'action ; sans `status`, 200.
    let p = prog(&answered(
        "expose action book as post \"/api/bookings\" returns booking(id => service_id);",
    ));
    assert_eq!(p.apis[0].status, 200);
    assert_eq!(
        p.apis[0].returns.as_ref().map(|r| r.args.clone()),
        Some(vec![RetSrc::Param(1), RetSrc::Default])
    );
    // Sans `returns`, rien n'est préparé.
    let p = prog(&answered("expose action book as post \"/api/bookings\" status 201;"));
    assert_eq!(p.apis[0].returns, None);
    // Une vue sans paramètre.
    let p = prog(&answered(
        "view mine() returns one as select s.id from staff s where s.user_id = session.user_id;
         policy mine: authenticated;
         expose action book as post \"/api/bookings\" returns mine();",
    ));
    assert_eq!(p.apis[0].returns.as_ref().map(|r| r.args.len()), Some(0));
}

#[test]
fn returns_is_refused_where_it_cannot_answer() {
    let on = |tail: &str| answered(&format!("expose action book as post \"/api/bookings\" {tail};"));
    // Sur une vue exposée.
    refused(
        &answered("expose view booking as get \"/api/bookings/{id}\" returns booking(id => id);"),
        "E0606",
        "`returns` on exposed view `booking`",
        "an exposed view answers with its own rows",
    );
    // Vue inconnue.
    refused(
        &on("returns nope(id => id)"),
        "E0211",
        "unknown view `nope`",
        "returns one",
    );
    // Vue qui n'est pas `returns one`.
    refused(
        &format!(
            "{} {}",
            listing("b.id", "order by b.id limit 5"),
            on("returns v(staff_id => staff)")
        ),
        "E0606",
        "view `v` is not `returns one`",
        "name a `returns one` view",
    );
    // Vue qui rend un fichier.
    refused(
        &format!(
            "table docs (id id primary key, owner id not null references auth_user(id) on delete cascade, doc file not null);
             view doc(id id) returns one as select d.doc from docs d where d.id = :id and d.owner = session.user_id;
             policy doc: authenticated; {}",
            on("returns doc(id => id)")
        ),
        "E0606",
        "view `doc` returns a `file`",
        "the JSON API carries no file",
    );
    // Ordre : `status` avant `returns`.
    refused(
        &on("returns booking(id => id) status 201"),
        "E0101",
        "unexpected `status`",
        "",
    );
}

#[test]
fn the_arguments_of_returns_name_values_of_the_action() {
    let on = |args: &str| {
        answered(&format!(
            "expose action book as post \"/api/bookings\" returns booking({args});"
        ))
    };
    // Ni `:param`, ni littéral, ni `session.user_id`.
    for bad in [
        "id => :id",
        "id => 3",
        "id => session.user_id",
        "id => null",
        "id => 'x'",
    ] {
        refused(
            &on(bad),
            "E0101",
            "expected the name of a returned value",
            "without `:`",
        );
    }
    // Nom inconnu : la liste de ce qui se passe.
    refused(
        &on("id => booking_id"),
        "E0606",
        "`booking_id` is neither a value returned by action `book` nor one of its parameters",
        "returned values of `book`: id, staff; parameters: staff_id, service_id, start, note",
    );
    // Paramètre de la vue inconnu, donné deux fois, obligatoire absent.
    refused(
        &on("id => id, nope => id"),
        "E0606",
        "view `booking` has no parameter `nope`",
        "parameters of `booking`: id, wide",
    );
    refused(
        &on("id => id, id => staff"),
        "E0207",
        "argument `id` is given twice",
        "once",
    );
    refused(
        &on(""),
        "E0606",
        "`returns booking(...)` misses required argument `id`",
        "add `id => <name>`",
    );
    refused(
        &on("id => id, wide => id"),
        "E0205",
        "argument `wide` expects `bool`, but `id` of action `book` is `id`",
        "pass a `bool`",
    );
    // Types, comme pour un `load`.
    refused(
        &on("id => start"),
        "E0205",
        "argument `id` expects `id`, but `start` of action `book` is `timestamp`",
        "pass a `id`",
    );
    // Un paramètre qui peut être `null` ne va pas à un paramètre obligatoire.
    refused(
        "view by_note(note text) returns one as select s.id from staff s where s.user_id = session.user_id;
         policy by_note: authenticated;
         action a(note text = null) as begin update staff set user_id = session.user_id where user_id = session.user_id; end;
         policy a: authenticated;
         expose action a as post \"/api/a\" returns by_note(note => note);",
        "E0205",
        "action parameter `note` may be null, but `note` of view `by_note` is required",
        "remove the default of `note`",
    );
    // Le même nom pour une valeur rendue et un paramètre : ambigu.
    refused(
        "view one(id id) returns one as select s.id from staff s where s.id = :id and s.user_id = session.user_id;
         policy one: authenticated;
         action a(id id) as begin return :id as id; end;
         policy a: authenticated;
         expose action a as post \"/api/a\" returns one(id => id);",
        "E0606",
        "`id` names both a returned value and a parameter of action `a`",
        "rename the returned value",
    );
}

#[test]
fn a_password_is_never_passed_to_the_view_of_an_answer() {
    refused(
        "view by_text(t text) returns one as select s.id from staff s where s.user_id = session.user_id;
         policy by_text: authenticated;
         action change(password text) as begin auth_set_password(session.user_id, :password); end;
         policy change: authenticated;
         expose action change as post \"/api/password\" returns by_text(t => password);",
        "E0606",
        "parameter `password` of action `change` is a password and is not passed to a view",
        "pass an identifier instead",
    );
}

const OPERATOR_TOML: &str = "name = \"resa\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

fn errs_toml(toml: &str, extra: &str) -> Vec<(&'static str, String, String)> {
    let mut set = src(extra, &[]);
    set.toml = Some(toml.to_string());
    let res = check(&set);
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

#[test]
fn an_operator_action_answers_with_an_operator_view_only() {
    let app = |action: &str, view: &str, expose: &str| {
        format!(
            "view one(id id) returns one as select s.id, s.name from services s where s.id = :id;
             policy one: {view};
             action add(name text) as begin
               let id = insert into services (name, price) values (:name, 0) returning id;
               return :id as id;
             end;
             policy add: {action};
             expose action add as post \"/api/services\" returns one(id => id);
             {expose}"
        )
    };
    // Les deux `operator` : admis, la route exige le secret.
    let got = errs_toml(OPERATOR_TOML, &app("operator", "operator", ""));
    assert!(got.is_empty(), "{got:#?}");
    // L'un sans l'autre : refusé dans les deux sens.
    let got = errs_toml(OPERATOR_TOML, &app("operator", "public", ""));
    assert_eq!(got.len(), 1, "{got:#?}");
    assert_eq!(got[0].0, "E0306");
    assert!(
        got[0].1.contains("action `add` is `operator`, but view `one` is not"),
        "{got:#?}"
    );
    let got = errs_toml(OPERATOR_TOML, &app("authenticated", "operator", ""));
    assert_eq!(got.len(), 1, "{got:#?}");
    assert_eq!(got[0].0, "E0306");
    assert!(
        got[0].1.contains("view `one` is `operator`, but action `add` is not"),
        "{got:#?}"
    );
    // Une action intégrée ne répond pas par une vue.
    let got = errs_toml(
        OPERATOR_TOML,
        &app(
            "operator",
            "operator",
            "expose action clock_read as get \"/_ops/clock\" returns one(id => id);",
        ),
    );
    assert_eq!(got.len(), 1, "{got:#?}");
    assert_eq!(got[0].0, "E0606");
    assert!(
        got[0]
            .1
            .contains("built-in action `clock_read` cannot answer with a view"),
        "{got:#?}"
    );
}

// ---- Codes d'erreur du contrat : `[api.errors]` ----

fn toml_error(section: &str, message: &str, fix: &str) {
    let got = errs_toml(&format!("{TOML}{section}"), "");
    assert_eq!(got.len(), 1, "{section}\n{got:#?}");
    assert_eq!(got[0].0, "E0130", "{got:#?}");
    assert!(got[0].1.contains(message), "{got:#?}");
    assert!(got[0].2.contains(fix), "{got:#?}");
}

#[test]
fn api_errors_renames_the_codes_of_the_server() {
    let mut set = src("", &[]);
    assert!(check(&set).program.unwrap().config.api_errors.is_empty());
    set.toml = Some(format!(
        "{TOML}[api.errors]\ninvalid_param = \"invalid\" # deux codes, un nom\ninvalid_cursor = \"invalid\"\nunauthenticated = \"unauthorized\"\n"
    ));
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        res.program.unwrap().config.api_errors,
        [
            pair("invalid_param", "invalid"),
            pair("invalid_cursor", "invalid"),
            pair("unauthenticated", "unauthorized")
        ]
    );
    // Chaque code du serveur se renomme.
    let all: String = API_ERROR_CODES.iter().map(|c| format!("{c} = \"x_{c}\"\n")).collect();
    assert!(errs_toml(&format!("{TOML}[api.errors]\n{all}"), "").is_empty());
    // La section vide est admise.
    assert!(errs_toml(&format!("{TOML}[api.errors]\n"), "").is_empty());
}

#[test]
fn api_errors_refuses_unknown_codes_and_malformed_names() {
    // Clé inconnue : la liste des codes du serveur. Le code d'un `check`
    // n'en est pas un.
    toml_error(
        "[api.errors]\ntitle_length = \"bad_title\"\n",
        "`title_length` is not an error code of the server",
        &API_ERROR_CODES.join(", "),
    );
    toml_error(
        "[api.errors]\nbad_body = \"bad\"\n",
        "`bad_body` is not an error code of the server",
        "the code of a `check` is renamed in the source",
    );
    // Valeur : `[a-z][a-z0-9_]{0,39}`, entre guillemets.
    for bad in [
        "invalid",
        "\"\"",
        "\"Invalid\"",
        "\"1bad\"",
        "\"_bad\"",
        "\"bad-code\"",
        "\"bad code\"",
        "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"",
        "400",
    ] {
        toml_error(
            &format!("[api.errors]\ninvalid_param = {bad}\n"),
            "the new name of error code `invalid_param` must be a quoted lowercase identifier",
            "40 characters at most",
        );
    }
    // Quarante caractères : admis.
    assert!(
        errs_toml(
            &format!("{TOML}[api.errors]\ninvalid_param = \"{}\"\n", "a".repeat(40)),
            ""
        )
        .is_empty()
    );
    // Une clé, une fois.
    toml_error(
        "[api.errors]\nnot_found = \"missing\"\nnot_found = \"gone\"\n",
        "error code `not_found` is renamed twice",
        "keep one line",
    );
    // Une seule forme : la section `[api.errors]`.
    let got = errs_toml(
        &format!("{TOML}[api]\nerrors = {{ invalid_param = \"invalid\" }}\n"),
        "",
    );
    assert!(got.iter().all(|e| e.0 == "E0130"), "{got:#?}");
    assert!(got[0].1.contains("unknown section `[api]`"), "{got:#?}");
    assert!(got[0].2.contains("`[api.errors]`"), "{got:#?}");
}
