//! Suites du premier jet de Réservations : ce que la vérification accepte,
//! refuse et prépare pour les listes de valeurs, les noms réservés de
//! paramètres, `else 'code'` d'un paramètre de page, la jointure par un
//! paramètre, le `or` de vues, l'expression d'agrégats d'une sous-requête
//! scalaire, et les petits correctifs.

use lingot_check::ir::{Access, CExpr, CStmt, ColType, InsertValue, Policy, Program, Src, Ty};
use lingot_check::report::{access, access_json, access_text, explain};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
enum role ('client', 'staff');
enum status ('pending', 'confirmed', 'cancelled');
enum reason ('client', 'staff', 'expired');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, name text not null, role role not null, unique (user_id));
table services (id id primary key, name text not null, duration_min int not null, active bool not null default true);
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
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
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

fn view<'p>(p: &'p Program, name: &str) -> &'p lingot_check::ir::View {
    &p.views[p.view(name).unwrap_or_else(|| panic!("no view {name}"))]
}

fn plan(p: &Program, name: &str) -> String {
    explain(p, name).unwrap().plan.join("\n")
}

// ---- 3. Liste de valeurs nues ----

const SLOTS: &str = "view slots(service_id id, day date) returns one as
  select s.name,
         array(select :day + interval '9 hours' + g.value * interval '15 minutes'
               from generate_series(0, 3) g order by g.value limit 4) as slots,
         array(select b.id from bookings b where b.service_id = s.id order by b.id limit 10) as ids,
         array(select b.id as id from bookings b where b.service_id = s.id order by b.id limit 10) as objects,
         array(select b.id, b.start from bookings b where b.service_id = s.id order by b.id limit 10) as pairs
  from services s where s.id = :service_id;
policy slots: public;";

#[test]
fn an_array_of_one_unnamed_expression_is_a_list_of_values() {
    let p = prog(SLOTS);
    let out = &view(&p, "slots").out;
    // Une seule expression sans alias, colonne ou calcul : des valeurs.
    assert_eq!(out[1].ty, Ty::Values(ColType::Timestamp));
    assert_eq!(out[2].ty, Ty::Values(ColType::Id));
    // Un alias, même sur une seule colonne, ou plusieurs colonnes : des objets.
    let names = |ty: &Ty| match ty {
        Ty::List(fields) => fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(names(&out[3].ty), ["id"]);
    assert_eq!(names(&out[4].ty), ["id", "start"]);
    // Deux expressions sans alias gardent la règle : chacune se nomme.
    refused(
        "view v(day date) returns one as select s.id, array(select g.value + 1, g.value from generate_series(0, 3) g order by g.value limit 4) as xs from services s where s.id = 1; policy v: public;",
        "E0206",
        "selected expression has no name",
        "name it with `as`",
    );
}

#[test]
fn a_template_reads_a_value_of_a_list_by_its_name_alone() {
    let page = "page \"/s/{service_id}\" (service_id id, day date) load v = slots(service_id => :service_id, day => :day) render \"s.html\";";
    let p = prog_with(
        &format!("{SLOTS}\n{page}"),
        &[(
            "s.html",
            "{{#each v.slots as s}}<a href=\"/book?start={{s}}\">{{s}}</a>{{else}}rien{{/each}}{{#each v.ids as i}}{{i}}{{/each}}{{#each v.pairs as x}}{{x.id}}{{/each}}{{#if v.slots}}oui{{/if}}",
        )],
    );
    // `{{s}}` : la valeur de la ligne courante, typée.
    let page = &p.pages.iter().find(|p| p.path == "/s/{service_id}").unwrap();
    fn outs(ops: &[lingot_check::ir::Op], found: &mut Vec<(Src, ColType)>) {
        for op in ops {
            match op {
                lingot_check::ir::Op::Out { src, ty, .. } => found.push((src.clone(), *ty)),
                lingot_check::ir::Op::Each { body, els, .. } => {
                    outs(body, found);
                    outs(els, found);
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    outs(&page.template, &mut found);
    assert_eq!(found[0], (Src::VarField { var: 0, field: 0 }, ColType::Timestamp));
    assert_eq!(found[2], (Src::VarField { var: 1, field: 0 }, ColType::Id));

    let with = |html: &str| -> Vec<(&'static str, String, String)> {
        errs_with(
            &format!(
                "{SLOTS}\n{page_decl}",
                page_decl = "page \"/s/{service_id}\" (service_id id, day date) load v = slots(service_id => :service_id, day => :day) render \"s.html\";"
            ),
            &[("s.html", html)],
        )
    };
    // `{{s.x}}` : une valeur n'a pas de champ.
    let e = with("{{#each v.slots as s}}{{s.start}}{{/each}}");
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0505");
    assert!(e[0].1.contains("`s` is one value of a list of values"), "{e:#?}");
    assert!(e[0].2.contains("write `{{s}}`"), "{e:#?}");
    // `{{x}}` seul : valable seulement pour une liste de valeurs.
    let e = with("{{#each v.pairs as x}}{{x}}{{/each}}");
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0505");
    assert!(e[0].1.contains("`x` is not a value"), "{e:#?}");
    assert!(e[0].2.contains("write `x.<field>`"), "{e:#?}");
    // Une liste de valeurs ne s'affiche pas en bloc.
    let e = with("{{v.slots}}");
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].0 == "E0505" && e[0].1.contains("is a list and cannot be printed"),
        "{e:#?}"
    );
}

// ---- 4. Mots réservés comme noms de paramètres ----

#[test]
fn a_parameter_may_carry_a_reserved_name() {
    let p = prog_with(
        "
predicate after(from timestamp) as :from <= now();
view stats(from date = null, to date = null, order int = null, limit int = null, end bool = null) returns one as
  select count(*) as n from bookings b
  where b.client_id = session.user_id
    and (:from is null or b.start >= :from + interval '0 seconds')
    and (:to is null or b.start < :to + interval '1 day')
    and (:order is null or b.duration_min >= :order)
    and (:limit is null or b.duration_min <= :limit)
    and (:end is null or :end = true)
    and after(b.start);
policy stats: authenticated;
expose view stats as get \"/api/stats\";
action shift(id id, from timestamp, to timestamp, set int = null) as
begin
  check :from < :to else 'bad_range';
  update bookings set start = :to where id = :id and client_id = session.user_id and start = :from;
  return :to as moved_to;
end;
policy shift: authenticated;
view moved(from timestamp) returns one as select count(*) as n from bookings b where b.client_id = session.user_id and b.start = :from;
policy moved: authenticated;
expose action shift as post \"/api/bookings/{id}/shift\" returns moved(from => moved_to);
page \"/stats\" (from date = null, to date = null, limit int = null)
  load st = stats(from => :from, to => :to, limit => :limit) render \"stats.html\";
",
        &[(
            "stats.html",
            "<input name=\"from\" value=\"{{params.from}}\"><input name=\"to\" value=\"{{params.to}}\">{{st.n}}",
        )],
    );
    let names: Vec<&str> = view(&p, "stats").params.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["from", "to", "order", "limit", "end"]);
    // `limit` d'une vue qui n'est pas `page n max m` : un paramètre comme un autre.
    let page = p.pages.iter().find(|x| x.path == "/stats").unwrap();
    assert_eq!(page.loads[0].limit, None);
    assert_eq!(page.loads[0].args.len(), 5);
}

#[test]
fn implicit_parameters_and_other_names_stay_reserved() {
    // `cursor` : implicite d'une vue `page`.
    refused(
        "view v(cursor text = null) as select b.id from bookings b where b.client_id = session.user_id order by b.start, b.id page 5; policy v: authenticated;",
        "E0207",
        "parameter name `cursor` is reserved here",
        "receives `cursor` implicitly",
    );
    // `limit` : implicite d'une vue `page n max m`.
    refused(
        "view v(limit int = null) as select b.id from bookings b where b.client_id = session.user_id order by b.start, b.id page 5 max 10; policy v: authenticated;",
        "E0207",
        "parameter name `limit` is reserved here",
        "receives `limit` implicitly",
    );
    // Tables, colonnes, alias : leurs règles ne changent pas.
    for (source, what) in [
        ("table from (id id primary key);", "a table name"),
        ("table t (id id primary key, to_ int, order int);", "a column name"),
        (
            "view v() as select b.id from bookings from where from.client_id = session.user_id limit 1; policy v: authenticated;",
            "",
        ),
        (
            "view v() as select b.id as select from bookings b where b.client_id = session.user_id limit 1; policy v: authenticated;",
            "an alias",
        ),
    ] {
        let e = errs_with(source, &[]);
        assert!(e[0].0 == "E0101" && e[0].1.contains(what), "{source}\n{e:#?}");
    }
}

// ---- 5. `else 'code'` d'un paramètre de page ----

const DAY_VIEW: &str = "view of_day(service_id id, day date = null, n int = null) returns one as
  select s.name, :day is null as no_day from services s where s.id = :service_id;
policy of_day: is_client();";

#[test]
fn a_page_parameter_takes_an_else_code() {
    let p = prog_with(
        &format!(
            "{DAY_VIEW}\npage \"/s/{{service_id}}\" (service_id id, day date = null else 'bad_day', n int = 3 else 'bad_n', q text = null)
  load v = of_day(service_id => :service_id, day => :day) render \"s.html\";"
        ),
        &[("s.html", "{{v.name}}{{request.error}}")],
    );
    let page = p.pages.iter().find(|x| x.path == "/s/{service_id}").unwrap();
    assert_eq!(
        page.else_codes,
        [None, Some("bad_day".to_string()), Some("bad_n".to_string()), None]
    );
    // Sans `else`, rien ne change.
    assert!(
        p.pages
            .iter()
            .find(|x| x.path == "/login")
            .unwrap()
            .else_codes
            .is_empty()
    );
}

#[test]
fn a_misplaced_else_code_is_refused() {
    let page = |params: &str| {
        format!(
            "{DAY_VIEW}\npage \"/s/{{service_id}}\" ({params}) load v = of_day(service_id => :service_id) render \"s.html\";"
        )
    };
    let html = [("s.html", "{{v.name}}")];
    // Sans défaut : pas de valeur à prendre.
    refused_with(
        &page("service_id id, day date else 'bad_day'"),
        &html,
        "E0510",
        "parameter `day` has `else 'bad_day'` but no default",
        "`day date = null else 'bad_day'`",
    );
    // Segment du chemin.
    refused_with(
        &page("service_id id else 'bad_service'"),
        &html,
        "E0510",
        "path parameter `service_id` cannot have `else 'bad_service'`",
        "a parameter of the query string",
    );
    // Un texte n'est jamais mal formé.
    refused_with(
        &page("service_id id, q text = null else 'bad_q'"),
        &html,
        "E0510",
        "parameter `q` is a `text`",
        "remove `else '...'`",
    );
    // Le code a la forme des codes de `check`.
    refused_with(
        &page("service_id id, day date = null else 'Bad Day'"),
        &html,
        "E0510",
        "error code 'Bad Day' is not an identifier",
        "'bad_day'",
    );
    // Ailleurs que sur une page.
    for (source, what) in [
        (
            "view v(day date = null else 'bad') as select b.id from bookings b where b.client_id = session.user_id limit 1; policy v: authenticated;",
            "view",
        ),
        (
            "action a(day date = null else 'bad') as begin return :day as day; end; policy a: authenticated;",
            "action",
        ),
        ("predicate p(day date else 'bad') as :day is null;", "predicate"),
    ] {
        refused(
            source,
            "E0510",
            &format!("parameter `day` of a {what} cannot have `else '<code>'`"),
            "only a page parameter",
        );
    }
}

// ---- 6. Table jointe atteinte par un paramètre ----

#[test]
fn a_joined_table_is_reached_by_a_parameter() {
    let p = prog(
        "view staff_for(service_id id) as
  select p.user_id, p.name, s.name as service_name, s.duration_min
  from profiles p join services s on s.id = :service_id
  where p.role = 'staff' and s.active = true
  order by p.user_id limit 10 scan (profiles);
policy staff_for: is_client();
view mine(service_id id) as
  select b.id, s.name from bookings b join services s on s.id = :service_id
  where b.client_id = session.user_id order by b.start, b.id page 5;
policy mine: authenticated;
view by_name(code text) as
  select b.id, p.name from bookings b join profiles p on p.user_id = session.user_id
  where b.client_id = session.user_id order by b.id limit 5;
policy by_name: authenticated;",
    );
    // La table déclarée par `scan` mène ; la table jointe est lue par son
    // identifiant, donné par le paramètre.
    let v = view(&p, "staff_for");
    assert_eq!(v.query.steps.len(), 2);
    assert!(v.query.steps[0].unbounded && p.schema.tables[v.query.steps[0].table].name == "profiles");
    assert_eq!(v.query.steps[1].access, Access::Point { id: CExpr::Param(0) });
    assert!(!v.query.steps[1].unbounded);
    let text = plan(&p, "staff_for");
    assert!(
        text.contains("PointGet services") && text.contains(":service_id"),
        "{text}"
    );
    assert!(text.contains("declared scan"), "{text}");
    // Sans `scan` : chaque table a son égalité.
    let v = view(&p, "mine");
    assert!(v.query.steps.iter().all(|s| !s.unbounded));
    assert!(
        v.query
            .steps
            .iter()
            .any(|s| s.access == Access::Point { id: CExpr::Param(0) })
    );
    // Égalité d'index avec `session.user_id`.
    let v = view(&p, "by_name");
    assert!(v.query.steps.iter().all(|s| !s.unbounded));
}

#[test]
fn e0401_names_the_table_that_nothing_bounds() {
    // `profiles` n'a ni égalité ni `scan` : c'est elle, pas `services`.
    refused(
        "view v(service_id id) as select p.user_id, s.name from profiles p join services s on s.id = :service_id where p.role = 'staff' order by p.user_id limit 10; policy v: is_client();",
        "E0401",
        "full scan of table `profiles`",
        "end the view with `scan (profiles)`",
    );
    // `bookings` attend `services`, que rien ne borne : E0401 nomme `services`.
    refused(
        "view v() as select p.user_id, b.id from profiles p join bookings b on b.duration_min = s.duration_min + 0 join services s on s.active = true where p.user_id = session.user_id order by b.id limit 10; policy v: authenticated;",
        "E0401",
        "full scan of table `services`",
        "add an equality",
    );
    // Une table jointe ne se déclare toujours pas.
    refused(
        "view v(service_id id) as select p.user_id, s.name from services s join profiles p on p.role = 'staff' where s.id = :service_id order by p.user_id limit 10; policy v: is_client();",
        "E0401",
        "full scan of table `profiles`",
        "add an equality",
    );
    // Une égalité borne déjà la table : `scan` reste inutile.
    refused(
        "view v(service_id id) as select b.id, s.name from bookings b join services s on s.id = :service_id where b.service_id = s.id order by b.id limit 10 scan (bookings); policy v: is_client();",
        "E0406",
        "`scan (bookings)` is useless",
        "remove `scan (...)`",
    );
}

// ---- 7. Une route, plusieurs vues : `or` ----

fn listing(name: &str, filter: &str, tail: &str, policy: &str) -> String {
    format!(
        "view {name}(status status = null) as
  select b.id, b.status, s.id as service.id, s.name as service.name, b.start
  from bookings b join services s on s.id = b.service_id
  where {filter}(:status is null or b.status = :status)
  order by b.start, b.id {tail};
policy {name}: {policy};\n"
    )
}

fn two_listings() -> String {
    listing("all_bookings", "", "page 50 max 100 scan (bookings)", "is_staff()")
        + &listing(
            "my_bookings",
            "b.client_id = session.user_id and ",
            "page 50 max 100",
            "is_client()",
        )
}

#[test]
fn one_route_tries_several_views_in_order() {
    let p = prog_with(
        &(two_listings()
            + "expose view all_bookings or my_bookings as get \"/api/bookings\";
page \"/bookings\" (status status = null, cursor text = null)
  load b = all_bookings(status => :status, cursor => :cursor) or my_bookings(cursor => :cursor)
  render \"b.html\";"),
        &[(
            "b.html",
            "{{#each b.rows as x}}{{x.id}} {{x.service.name}}{{/each}}{{b.next_cursor}}",
        )],
    );
    let (all, mine) = (p.view("all_bookings").unwrap(), p.view("my_bookings").unwrap());
    let api = p.apis.iter().find(|a| a.path == "/api/bookings").unwrap();
    assert_eq!((api.target, api.alts.as_slice()), (all, [mine].as_slice()));
    let page = p.pages.iter().find(|x| x.path == "/bookings").unwrap();
    let load = &page.loads[0];
    assert_eq!((load.view, load.alts.len(), load.alts[0].view), (all, 1, mine));
    // Chaque appel d'un `load` a ses propres arguments.
    assert_eq!(load.cursor, Some(1));
    assert_eq!(load.alts[0].cursor, Some(1));
    assert_eq!(load.alts[0].args, [lingot_check::ir::ArgSrc::Default]);
    // Le plan de chaque branche : le personnel parcourt, le client lit son index.
    let staff = plan(&p, "all_bookings");
    assert!(staff.contains("declared scan"), "{staff}");
    assert!(
        staff.contains("Or get /api/bookings: all_bookings or my_bookings"),
        "{staff}"
    );
    assert!(
        staff.contains("Or page /bookings load b: all_bookings or my_bookings"),
        "{staff}"
    );
    let client = plan(&p, "my_bookings");
    assert!(!client.contains("scan"), "{client}");
    assert!(
        client.contains("IndexRange bookings") && client.contains("where client_id = session.user_id"),
        "{client}"
    );
    assert!(view(&p, "my_bookings").query.steps.iter().all(|s| !s.unbounded));
    // `lingot access` montre le lien, pour les deux vues.
    let entries = access(&p);
    for name in ["all_bookings", "my_bookings"] {
        let e = entries.iter().find(|e| e.name == name).unwrap();
        assert_eq!(
            e.or_routes,
            [
                "get /api/bookings: all_bookings or my_bookings",
                "page /bookings load b: all_bookings or my_bookings"
            ]
        );
    }
    assert!(access_json(&p).contains("\"or\":[\"get /api/bookings: all_bookings or my_bookings\""));
    assert!(
        access_text(&p)
            .contains("  or:     get /api/bookings: all_bookings or my_bookings (the first view whose policy admits the caller answers)\n")
    );
    // Une vue hors de tout `or` n'a pas la clé.
    let p = prog(&(two_listings() + "expose view my_bookings as get \"/api/bookings\";"));
    assert!(!access_json(&p).contains("\"or\""));
    assert!(p.apis[0].alts.is_empty());
    assert!(!plan(&p, "my_bookings").contains("Or "));
}

#[test]
fn views_joined_by_or_have_the_same_columns_form_and_parameters() {
    let expose = "expose view all_bookings or my_bookings as get \"/api/bookings\";";
    let all = || listing("all_bookings", "", "page 50 max 100 scan (bookings)", "is_staff()");
    let mine = |select: &str, params: &str, tail: &str| {
        format!(
            "view my_bookings({params}) as select {select} from bookings b join services s on s.id = b.service_id
  where b.client_id = session.user_id order by b.start, b.id {tail}; policy my_bookings: is_client();\n"
        )
    };
    let cols = "b.id, b.status, s.id as service.id, s.name as service.name, b.start";
    let ok_params = "status status = null";
    // Colonnes : nom, type, objet, ordre.
    for (select, why) in [
        (
            "b.id, b.status, s.id as service.id, s.name as service.name",
            "one selects more columns",
        ),
        (
            "b.id, b.status, s.id as service.id, s.name as service.label, b.start",
            "column 4 is `service.name` in `all_bookings` and `service.label` in `my_bookings`",
        ),
        (
            "b.id, b.status, s.id as service.id, b.start, s.name as service.name",
            "the keys of object `service` are not the same, or not in the same order",
        ),
        (
            "b.id, b.status, s.id as service.id, s.duration_min as service.name, b.start",
            "column `service.name` has not the same type",
        ),
        (
            "b.id, b.status, s.id as svc.id, s.name as svc.name, b.start",
            "column 3 is `service.id` in `all_bookings` and `svc.id` in `my_bookings`",
        ),
    ] {
        refused(
            &(all() + &mine(select, ok_params, "page 50 max 100") + expose),
            "E0607",
            why,
            "select the same columns in both",
        );
    }
    // Forme.
    for (tail, why) in [
        ("page 50", "`page 50 max 100` and `page 50`"),
        ("page 20 max 100", "`page 50 max 100` and `page 20 max 100`"),
        ("limit 50", "`page 50 max 100` and `limit 50`"),
    ] {
        refused(
            &(all() + &mine(cols, ok_params, tail) + expose),
            "E0607",
            why,
            "end both views the same way",
        );
    }
    // Paramètres d'un `expose` : noms, types, défauts.
    for params in [
        "",
        "status status",
        "state status = null",
        "status status = 'pending'",
        "status status = null, q text = null",
    ] {
        refused(
            &(all() + &mine(cols, params, "page 50 max 100") + expose),
            "E0607",
            "do not declare the same parameters",
            "declare the same parameters in both",
        );
    }
    // Un `load` donne à chaque vue ses arguments : les paramètres peuvent différer.
    prog_with(
        &(all()
            + &mine(cols, "", "page 50 max 100")
            + "page \"/b\" (status status = null) load b = all_bookings(status => :status) or my_bookings() render \"b.html\";"),
        &[("b.html", "{{#each b.rows as x}}{{x.id}}{{/each}}")],
    );
    // `returns one` des deux côtés.
    prog(
        "view any_booking(id id) returns one as select b.id, b.start from bookings b where b.id = :id; policy any_booking: is_staff();
view my_booking(id id) returns one as select b.id, b.start from bookings b where b.id = :id and b.client_id = session.user_id; policy my_booking: authenticated;
expose view any_booking or my_booking as get \"/api/bookings/{id}\";",
    );
}

#[test]
fn a_misplaced_or_is_refused() {
    let two = two_listings();
    // Deux à quatre vues, chacune une fois.
    refused(
        &(two.clone() + "expose view all_bookings or my_bookings or all_bookings as get \"/api/bookings\";"),
        "E0607",
        "view `all_bookings` is named twice",
        "name each view once",
    );
    let five: String = (1..=5)
        .map(|i| {
            listing(
                &format!("v{i}"),
                "b.client_id = session.user_id and ",
                "limit 5",
                "authenticated",
            )
        })
        .collect();
    refused(
        &(five.clone() + "expose view v1 or v2 or v3 or v4 or v5 as get \"/api/v\";"),
        "E0607",
        "more than four views",
        "two to four views",
    );
    assert_eq!(
        prog(&(five + "expose view v1 or v2 or v3 or v4 as get \"/api/v\";")).apis[0]
            .alts
            .len(),
        3
    );
    // Vue inconnue.
    refused(
        &(two.clone() + "expose view all_bookings or nope as get \"/api/bookings\";"),
        "E0211",
        "unknown view `nope`",
        "declared views",
    );
    // Une action n'a pas de `or`.
    refused(
        &(two.clone()
            + "action a() as begin return 1 as n; end; policy a: authenticated; expose action a or all_bookings as post \"/api/a\";"),
        "E0607",
        "`or` after exposed action `a`",
        "only views are joined by `or`",
    );
    // Une vue `public` admet tout le monde : rien après elle.
    refused(
        &(listing("open", "b.client_id = session.user_id and ", "limit 5", "public")
            + &listing("mine", "b.client_id = session.user_id and ", "limit 5", "authenticated")
            + "expose view open or mine as get \"/api/v\";"),
        "E0607",
        "view `open` is `public`",
        "`open` last",
    );
    // Une vue `operator` ne se joint pas.
    refused(
        &(listing("ops", "", "limit 5", "operator")
            + &listing("mine", "b.client_id = session.user_id and ", "limit 5", "authenticated")
            + "expose view mine or ops as get \"/api/v\";"),
        "E0607",
        "an `operator` view cannot be joined by `or`",
        "expose it alone",
    );
    // Dans un `load`, les mêmes contrôles.
    refused_with(
        &(two + "page \"/b\" () load b = all_bookings() or my_bookings() or my_bookings() render \"b.html\";"),
        &[("b.html", "{{#each b.rows as x}}{{x.id}}{{/each}}")],
        "E0607",
        "view `my_bookings` is named twice",
        "load x = a(...) or b(...)",
    );
}

// ---- 8. Expression d'agrégats dans une sous-requête scalaire ----

#[test]
fn a_scalar_subquery_computes_over_aggregates() {
    let p = prog(
        "view planning(day date) as
  select p.user_id,
         (select coalesce((100 * sum(b.duration_min) + 270) / 540, 0) from bookings b
            where b.staff_id = p.user_id and b.start >= :day + interval '0 seconds') as occupancy,
         (select case when count(*) = 0 then 0 else (2 * sum(b.duration_min) + count(*)) / (2 * count(*)) end
            from bookings b where b.staff_id = p.user_id) as average,
         (select max(b.duration_min) - min(b.duration_min) from bookings b where b.staff_id = p.user_id) as spread,
         (select count(*) from bookings b where b.staff_id = p.user_id) as n
  from profiles p where p.user_id = session.user_id limit 1;
policy planning: is_staff();",
    );
    let v = view(&p, "planning");
    let scalars: Vec<&CExpr> = v.query.project.iter().skip(1).collect();
    // Deux agrégats identiques n'en font qu'un (15 décembre 2026) : la
    // moyenne lit `count(*)` trois fois et le calcule une fois.
    for (e, aggs) in scalars.iter().zip([1, 2, 2, 1]) {
        let CExpr::Scalar(q) = e else { panic!("{e:?}") };
        assert!(q.grouped && q.group_by.is_empty());
        assert_eq!(q.aggs.len(), aggs, "{q:?}");
        // Bornée comme avant : l'égalité avec la ligne mène la lecture.
        assert!(q.steps.iter().all(|s| !s.unbounded));
    }
    assert_eq!(v.out[1].ty, Ty::Scalar(ColType::Int));
}

#[test]
fn a_scalar_subquery_still_needs_aggregates_and_an_equality() {
    let v = |sub: &str| {
        format!(
            "view v() as select p.user_id, ({sub}) as x from profiles p where p.user_id = session.user_id limit 1; policy v: authenticated;"
        )
    };
    // Une colonne hors agrégat.
    refused(
        &v("select sum(b.duration_min) + b.duration_min from bookings b where b.staff_id = p.user_id"),
        "E0214",
        "selected column is neither grouped nor aggregated",
        "wrap it in",
    );
    // Aucun agrégat : pas une sous-requête de Lingot. Deux valeurs : refusé.
    refused(
        &v("select b.duration_min * 2 from bookings b where b.staff_id = p.user_id"),
        "E0110",
        "a scalar subquery is not part of Lingot",
        "only an aggregate per row exists",
    );
    refused(
        &v("select count(*), sum(b.duration_min) from bookings b where b.staff_id = p.user_id"),
        "E0404",
        "`(select ...)` must select exactly one aggregate",
        "one value made of aggregates",
    );
    // Sans égalité avec la ligne.
    refused(
        &v("select (100 * sum(b.duration_min) + 270) / 540 from bookings b where b.staff_id = session.user_id"),
        "E0404",
        "is not correlated with the outer row",
        "an equality with the outer row",
    );
}

// ---- 9. Petits correctifs ----

#[test]
fn a_check_of_not_null_narrows_the_following_statements() {
    // `staff_id` est `not null` : sans le `check`, `:staff` « peut être nul ».
    let body = |check: &str| {
        format!(
            "action book(service_id id, start timestamp, staff id = null, minutes int = null) as
begin
  {check}
  insert into bookings (client_id, staff_id, service_id, start, duration_min)
    values (session.user_id, :staff, :service_id, :start, :minutes);
end;
policy book: authenticated;"
        )
    };
    prog(&body(
        "check :staff is not null and :minutes is not null else 'missing';",
    ));
    prog(&body(
        "check :staff is not null else 'missing'; check :minutes > 0 and :minutes is not null else 'missing';",
    ));
    // Une variable `let` aussi.
    prog(
        "action book(service_id id, start timestamp) as
begin
  let staff = select p.user_id from profiles p where p.user_id = session.user_id;
  check :staff is not null else 'not_staff';
  insert into bookings (client_id, staff_id, service_id, start, duration_min)
    values (session.user_id, :staff, :service_id, :start, 30);
end;
policy book: authenticated;",
    );
    // Seule cette forme rétrécit : ni `or`, ni `not (... is null)`, ni une
    // comparaison ; et jamais avant le `check`.
    for check in [
        "",
        "check :staff is not null or :minutes is not null else 'missing'; check :minutes is not null else 'm';",
        "check not (:staff is null) else 'missing'; check :minutes is not null else 'm';",
        "check :staff = session.user_id else 'missing'; check :minutes is not null else 'm';",
    ] {
        let e = errs_with(&body(check), &[]);
        assert!(
            e.iter().any(|x| x.0 == "E0205" && x.1.contains("may be null")),
            "{check}\n{e:#?}"
        );
    }
    let late = "action book(service_id id, start timestamp, staff id = null) as
begin
  insert into bookings (client_id, staff_id, service_id, start, duration_min)
    values (session.user_id, :staff, :service_id, :start, 30);
  check :staff is not null else 'missing';
end;
policy book: authenticated;";
    assert!(errs_with(late, &[]).iter().any(|x| x.0 == "E0205"));
}

#[test]
fn a_let_made_of_literals_fits_an_enumeration() {
    let p = prog(
        "action cancel(id id, by_staff bool) as
begin
  let who = case when :by_staff then 'staff' else 'client' end;
  let fixed = 'expired';
  update bookings set status = 'cancelled', cancel_reason = :who where id = :id and client_id = session.user_id;
  update bookings set cancel_reason = :fixed where id = :id and client_id = session.user_id and cancel_reason = :who;
  return :who as who;
end;
policy cancel: authenticated;",
    );
    let a = &p.actions[p.action("cancel").unwrap()];
    // La variable reste un texte ; à l'usage, chaque littéral devient la
    // valeur de l'énumération.
    assert_eq!(a.returns, [("who".to_string(), ColType::Text)]);
    let CStmt::Update { sets, .. } = &a.stmts[2] else {
        panic!()
    };
    let CExpr::Case(whens, _) = &sets[1].1 else {
        panic!("{:?}", sets[1].1)
    };
    assert_eq!(whens.len(), 2);
    // Un littéral hors de l'énumération : la variable n'est qu'un texte.
    refused(
        "action cancel(id id, by_staff bool) as
begin
  let who = case when :by_staff then 'staff' else 'nobody' end;
  update bookings set cancel_reason = :who where id = :id and client_id = session.user_id;
end;
policy cancel: authenticated;",
        "E0205",
        "",
        "",
    );
    // Un paramètre `text` ne se convertit pas.
    refused(
        "action cancel(id id, who text) as
begin
  update bookings set cancel_reason = :who where id = :id and client_id = session.user_id;
end;
policy cancel: authenticated;",
        "E0205",
        "",
        "",
    );
}

#[test]
fn a_bad_insert_value_does_not_also_miss_its_column() {
    // Une seule erreur : la valeur fautive. Pas de « gives no value » en plus.
    let e = errs_with(
        "action book(service_id id, start timestamp, staff id = null) as
begin
  insert into bookings (client_id, staff_id, service_id, start, duration_min)
    values (session.user_id, :staff, :service_id, :start, 30);
end;
policy book: authenticated;",
        &[],
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0205");
    // Une colonne vraiment absente garde son erreur.
    let e = errs_with(
        "action book(service_id id, start timestamp) as
begin
  insert into bookings (client_id, service_id, start, duration_min)
    values (session.user_id, :service_id, :start, 30);
end;
policy book: authenticated;",
        &[],
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(e[0].0 == "E0216" && e[0].1.contains("staff_id"), "{e:#?}");
    let _ = (InsertValue::Now, Policy::Public);
}

// Rapport n° 12 du testeur : `action a(_csrf text = null)` recevait le jeton
// CSRF du formulaire.
#[test]
fn a_parameter_name_never_starts_with_an_underscore() {
    for name in ["_csrf", "_back", "_then", "_x"] {
        for decl in [
            format!("action a({name} text = null) as begin return 1 as n; end; policy a: authenticated;"),
            format!(
                "view v({name} text = null) as select s.id from services s limit 1 scan (services); policy v: authenticated;"
            ),
        ] {
            refused(&decl, "E0207", "is reserved", "without the leading `_`");
        }
    }
}

// Rapport n° 13 du testeur : un `case` dont chaque branche juge l'utilisateur
// dépend de l'utilisateur.
#[test]
fn a_case_policy_depends_on_the_user_when_every_branch_does() {
    let action = "action a(flag bool) as begin return 1 as n; end;";
    prog(&format!(
        "{action} policy a: case when :flag then is_staff() else is_client() end;"
    ));
    prog(&format!("{action} policy a: case when :flag then is_staff() end;"));
    for rule in [
        "case when :flag then is_staff() else true end",
        "case when :flag then true else is_client() end",
        "case when is_staff() then true else true end",
    ] {
        refused(
            &format!("{action} policy a: {rule};"),
            "E0304",
            "does not depend",
            "session.user_id",
        );
    }
}

// ---- Fonction : une expression nommée ----

#[test]
fn a_function_names_an_expression_of_any_type() {
    let p = prog(
        "function euros(c int) as (:c / 100) || ',' || lpad(:c % 100, 2, '0') || ' €';
         function ends(start timestamp, minutes int) as :start + :minutes * interval '1 minute';
         view v(service_id id) as
           select b.id, euros(b.duration_min) as price, ends(b.start, b.duration_min) as until
           from bookings b where b.service_id = :service_id and ends(b.start, b.duration_min) > now()
           order by b.id limit 10;
         policy v: public;
         view t(service_id id) returns one as
           select euros(coalesce(sum(b.duration_min), 0)) as total from bookings b where b.service_id = :service_id;
         policy t: public;",
    );
    let v = view(&p, "v");
    assert_eq!(
        v.out[1].ty,
        lingot_check::ir::Ty::Scalar(lingot_store::value::ColType::Text)
    );
    assert_eq!(
        v.out[2].ty,
        lingot_check::ir::Ty::Scalar(lingot_store::value::ColType::Timestamp)
    );
    // Une fonction n'est pas une condition, un prédicat reste un booléen.
    let got = errs_with(
        "function twice(n int) as :n * 2;
         view v(service_id id) as select b.id from bookings b where b.service_id = :service_id and twice(b.duration_min) order by b.id limit 10;
         policy v: public;",
        &[],
    );
    assert!(got.iter().all(|e| e.0 == "E0205") && !got.is_empty(), "{got:#?}");
    refused(
        "predicate twice(n int) as :n * 2;",
        "E0205",
        "must be a boolean expression",
        "write a condition",
    );
    refused(
        "function a(n int) as a(:n) + 1;",
        "E0213",
        "calls itself",
        "not recursive",
    );
    // Chaque appel recopie son corps : la taille est plafonnée.
    let mut chain = String::from("function f0(a int) as :a;");
    for i in 1..24 {
        chain += &format!(" function f{i}(a int) as f{}(:a) + f{}(:a);", i - 1, i - 1);
    }
    let started = std::time::Instant::now();
    let got = errs_with(
        &format!(
            "{chain} view v(service_id id) returns one as select f23(s.duration_min) as n from services s where s.id = :service_id; policy v: public;"
        ),
        &[],
    );
    assert!(started.elapsed().as_secs() < 5);
    assert!(
        got.iter().any(|e| e.0 == "E0213" && e.1.contains("more than 500")),
        "{got:#?}"
    );
    refused(
        "function euros(c int) as :c / 100; predicate euros(c int) as :c > 0;",
        "E0207",
        "already a function or a predicate",
        "another",
    );
}

#[test]
fn only_checks_the_characters_of_a_text() {
    prog(
        "action a(code text) as begin
           check length(:code) between 3 and 20 and only(:code, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') else 'bad_code';
         end;
         policy a: authenticated;",
    );
    refused(
        "action a(n int) as begin check only(:n, '0123456789') else 'bad'; end; policy a: authenticated;",
        "E0205",
        "first argument of `only`",
        "",
    );
}

// ---- `layout ... load` ----

const ME: &str = "view me() returns one as select p.name, p.role from profiles p where p.user_id = session.user_id;
view catalogue() as select s.id, s.name from services s order by s.id limit 50 scan (services);
policy catalogue: public;";
const BASE_HTML: (&str, &str) = (
    "base.html",
    "<nav>{{#if me.name}}{{me.name}} {{me.role}}{{/if}}</nav>{{> content}}",
);
const HOME_HTML: (&str, &str) = ("home.html", "{{#each c.rows as s}}{{s.name}}{{/each}}");

#[test]
fn a_layout_declares_what_it_loads() {
    let page = "page \"/\" () load c = catalogue() render \"home.html\" layout \"base.html\";";
    let p = prog_with(
        &format!("{ME} policy me: public; layout \"base.html\" load me = me(); {page}"),
        &[BASE_HTML, HOME_HTML],
    );
    let home = p.pages.iter().find(|x| x.path == "/").unwrap();
    assert_eq!(
        home.loads
            .iter()
            .map(|l| (l.name.as_str(), l.optional))
            .collect::<Vec<_>>(),
        [("c", false), ("me", true)]
    );
    // La page ne demande pas de session pour autant.
    assert!(!p.page_session(home));
    refused_with(
        &format!("{ME} policy me: authenticated; layout \"base.html\" load me = me(); {page}"),
        &[BASE_HTML, HOME_HTML],
        "E0511",
        "whose policy is not `public`",
        "policy me: public;",
    );
    refused_with(
        &format!(
            "{ME} policy me: public; layout \"base.html\" load me = me(); layout \"base.html\" load you = me(); {page}"
        ),
        &[BASE_HTML, HOME_HTML],
        "E0511",
        "declared twice",
        "keep one",
    );
    refused_with(
        &format!("{ME} policy me: public; layout \"base.html\" load c = me(); {page}"),
        &[("base.html", "{{> content}}"), HOME_HTML],
        "E0207",
        "load name `c` is already used",
        "distinct name",
    );
    refused_with(
        &format!("{ME} policy me: public; layout \"nope.html\" load me = me(); {page}"),
        &[("base.html", "{{> content}}"), HOME_HTML],
        "E0506",
        "nope.html",
        "",
    );
    refused_with(
        &format!(
            "{ME} policy me: public; layout \"base.html\" load c = catalogue(); page \"/\" () render \"home.html\" layout \"base.html\";"
        ),
        &[("base.html", "{{> content}}"), ("home.html", "<p>x</p>")],
        "E0511",
        "declares a `scan`",
        "bound it by `session.user_id`",
    );
    // Un gabarit commun ne lit pas les paramètres d'une page.
    let got = errs_with(
        "view one(id id) returns one as select s.name from services s where s.id = :id; policy one: public;
         layout \"base.html\" load me = one(id => :id);
         page \"/s/{id}\" (id id) render \"home.html\" layout \"base.html\";",
        &[("base.html", "{{me.name}}{{> content}}"), ("home.html", "<p>x</p>")],
    );
    assert!(
        got.len() == 1 && got[0].0 == "E0511" && got[0].1.contains("no page parameter"),
        "{got:#?}"
    );
}
