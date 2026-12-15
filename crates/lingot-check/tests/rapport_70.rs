//! Rapport de test n° 70 (15 décembre 2026), côté vérification.
//!
//! - A-M4 : une table lue dans un `array(...)` est liée à la ligne
//!   extérieure par une égalité, suite ou non ; l'égalité avec la valeur
//!   d'une suite ne borne pas plus qu'un littéral ; une table atteinte par
//!   une valeur se voit dans `lingot access` ;
//! - A-M2, A-m4, A-m5 : les notes d'un débit compté par périodes, d'un
//!   `failures` sans objet, d'une borne de suite laissée à l'appelant ; une
//!   limite mal placée dit où l'écrire ; une correction garde la limite ;
//! - A-m8 : la correction d'un second curseur compile ;
//! - A-m9 : l'invitation recopiée ne propose plus une voie qui ne compile pas ;
//! - B-m3 : un graphique dans un élément de phrase ou un conteneur inerte.

use lingot_check::{SourceSet, check, report};

const TOML: &str = "name = \"r70\"\n[data]\npath = \"data/r.redb\"\n";

/// L'application du testeur (`essais/testeur-70/ser`).
const SCHEMA: &str = "
enum grole ('user', 'admin');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, role grole not null default 'user', unique (user_id));
table workshops (id id primary key, name text not null, unique (name));
table members (id id primary key, workshop_id id not null references workshops(id) on delete cascade, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table interventions (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  client_name text not null,
  day date not null,
  created_at timestamp not null
);
predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate in_workshop(workshop_id id) as
  exists (select 1 from members m where m.workshop_id = :workshop_id and m.user_id = session.user_id) or is_admin();
";

fn set(parts: &[&str]) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), parts.concat())],
        ..Default::default()
    }
}

fn ok(parts: &[&str]) -> lingot_check::ir::Program {
    let r = check(&set(parts));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

fn one(parts: &[&str], code: &str) -> (String, String) {
    let errs = check(&set(parts)).errors;
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].code, code, "{errs:#?}");
    assert!(!errs[0].fix.is_empty() && errs[0].line > 0, "{errs:#?}");
    (errs[0].message.clone(), errs[0].fix.clone())
}

/// Le texte entre accents graves qui commence par `start`, dans une correction.
fn quoted<'a>(fix: &'a str, start: &str) -> &'a str {
    let from = fix
        .find(&format!("`{start}"))
        .unwrap_or_else(|| panic!("no `{start}` in {fix}"))
        + 1;
    let len = fix[from..].find('`').expect("closing quote");
    &fix[from..from + len]
}

// --- A-M4 ------------------------------------------------------------------

/// La vue du testeur, mot pour mot : un technicien de l'atelier 1 y lisait
/// les totaux du réseau et le nom d'un client d'un autre atelier.
const LEAK: &str = "
view leak(workshop_id id) as
  select w.id, w.name,
    array(select g.value as back, count(x.id) as n, max(x.client_name) as last_client
          from generate_series(0, 2) g
          left join interventions x on x.day = today() - g.value
          group by g.value order by g.value limit 3) as days
  from workshops w where w.id = :workshop_id order by w.id limit 1;
policy leak: in_workshop(:workshop_id);
";

#[test]
fn the_series_of_an_array_is_tied_to_the_outer_row_or_refused() {
    let (msg, fix) = one(&[SCHEMA, LEAK], "E0404");
    assert!(
        msg.contains("is not correlated with the outer row by an equality") && msg.contains("`interventions`"),
        "{msg}"
    );
    // La correction est la jointure récrite : collée telle quelle, la vue
    // compile et ne lit plus que l'atelier de la ligne.
    let join = quoted(&fix, "left join interventions x on ");
    assert_eq!(
        join,
        "left join interventions x on x.workshop_id = w.id and x.day = today() - g.value"
    );
    let fixed = LEAK.replace("left join interventions x on x.day = today() - g.value", join);
    let p = ok(&[SCHEMA, &fixed]);
    let entry = report::access(&p).into_iter().find(|e| e.name == "leak").unwrap();
    assert!(entry.scope.unwrap().by_value.is_empty());

    // La seconde forme du testeur : la table liée à un autre paramètre, que
    // la règle ne lit pas. Refusée de même.
    let other = LEAK
        .replace("leak(workshop_id id)", "leak(workshop_id id, other id)")
        .replace("on x.day =", "on x.workshop_id = :other and x.day =");
    let (msg, fix) = one(&[SCHEMA, &other], "E0404");
    assert!(msg.contains("is not correlated with the outer row"), "{msg}");
    assert!(fix.contains("x.workshop_id = w.id"), "{fix}");

    // Sans agrégat, le même trou : une liste de noms par jour, hors de
    // l'atelier. Refusée.
    let plain = "
view names(workshop_id id) as
  select w.id,
    array(select g.value as back, x.client_name
          from generate_series(0, 2) g
          join interventions x on x.day = today() - g.value
          order by g.value, x.id limit 50) as days
  from workshops w where w.id = :workshop_id order by w.id limit 1;
policy names: in_workshop(:workshop_id);
";
    let (_, fix) = one(&[SCHEMA, plain], "E0404");
    assert!(
        fix.contains("`join interventions x on x.workshop_id = w.id and x.day = today() - g.value`"),
        "{fix}"
    );

    // Une seconde table jointe par la seule valeur de la suite : refusée,
    // même quand la première est liée.
    let second = LEAK.replace(
        "left join interventions x on x.day = today() - g.value",
        "left join interventions x on x.workshop_id = w.id and x.day = today() - g.value
          left join interventions y on y.day = today() - g.value",
    );
    one(&[SCHEMA, &second], "E0404");

    // Un `array` sans suite et le total par ligne exigeaient déjà l'égalité.
    let (msg, _) = one(
        &[
            SCHEMA,
            "view a(workshop_id id) as select w.id, array(select x.client_name from interventions x where x.day = today() order by x.id limit 3) as names from workshops w where w.id = :workshop_id order by w.id limit 1;
policy a: in_workshop(:workshop_id);",
        ],
        "E0401",
    );
    assert!(msg.contains("full scan of table `interventions`"), "{msg}");
    one(
        &[
            SCHEMA,
            "view a(workshop_id id, other id) as select w.id, (select count(*) from interventions x where x.workshop_id = :other) as n from workshops w where w.id = :workshop_id order by w.id limit 1;
policy a: in_workshop(:workshop_id);",
        ],
        "E0404",
    );

    // Admis : la suite seule (aucune table), et la série liée à la ligne.
    ok(&[
        SCHEMA,
        "view ticks(workshop_id id) as
  select w.id,
    array(select g.value from generate_series(0, 6) g order by g.value limit 7) as ticks,
    array(select g.value as back, count(x.id) as n from generate_series(0, 6) g
          left join interventions x on x.workshop_id = w.id and x.day = today() - g.value
          group by g.value order by g.value limit 7) as days
  from workshops w where w.id = :workshop_id order by w.id limit 1;
policy ticks: in_workshop(:workshop_id);",
    ]);
}

/// Hors d'un `array`, une vue menée par une suite joint une table par la
/// valeur de la suite : admis comme avant (la lecture est bornée par
/// l'index), mais `lingot access` dit que la table est lue pour tous les
/// conteneurs. Sous une règle `public`, un `array` fait de même : rien
/// n'est cloisonné.
#[test]
fn a_table_reached_by_a_series_value_is_admitted_at_the_top_and_said() {
    let view = |rule: &str, on: &str| {
        format!(
            "view per_day(workshop_id id) as
  select g.value as back, count(x.id) as n
  from generate_series(0, 6) g left join interventions x on {on}x.day = today() - g.value
  group by g.value order by g.value limit 7;
policy per_day: {rule};"
        )
    };
    let p = ok(&[SCHEMA, &view("in_workshop(:workshop_id)", "")]);
    let entry = report::access(&p).into_iter().find(|e| e.name == "per_day").unwrap();
    assert_eq!(
        entry.scope.unwrap().by_value,
        ["interventions.day = a value of generate_series"]
    );
    let text = report::access_text(&p);
    assert!(
        text.contains("views that reach a table by a value, not by a reference, a parameter or the account: per_day"),
        "{text}"
    );
    // Liée au paramètre que la règle contrôle : plus rien à dire.
    let p = ok(&[
        SCHEMA,
        &view("in_workshop(:workshop_id)", "x.workshop_id = :workshop_id and "),
    ]);
    let entry = report::access(&p).into_iter().find(|e| e.name == "per_day").unwrap();
    assert!(entry.scope.unwrap().by_value.is_empty());
    // Sous `public`, l'`array` de l'attaque ne cloisonne rien : admis, et dit.
    let open = LEAK.replace("policy leak: in_workshop(:workshop_id);", "policy leak: public;");
    let p = ok(&[SCHEMA, &open]);
    let entry = report::access(&p).into_iter().find(|e| e.name == "leak").unwrap();
    assert_eq!(
        entry.scope.unwrap().by_value,
        ["interventions.day = a value of generate_series"]
    );
    // Sous `authenticated`, il est refusé comme sous une règle écrite.
    let signed = LEAK.replace("policy leak: in_workshop(:workshop_id);", "policy leak: authenticated;");
    one(&[SCHEMA, &signed], "E0404");
}

/// Liée par une égalité, mais sur une valeur et non sur une clé : la
/// sous-requête lit les lignes de tous les ateliers qui portent cette
/// valeur. Admis (une jointure par code est légitime), et dit.
#[test]
fn a_table_reached_by_a_value_shows_in_the_access_report() {
    let by = |body: &str| {
        let p = ok(&[
            SCHEMA,
            &format!("view v(workshop_id id) as {body};\npolicy v: in_workshop(:workshop_id);"),
        ]);
        let text = report::access_text(&p);
        let entry = report::access(&p).into_iter().find(|e| e.name == "v").unwrap();
        (entry.scope.unwrap().by_value, text)
    };
    for body in [
        "select w.id, array(select x.client_name from interventions x where x.client_name = w.name order by x.id limit 3) as a from workshops w where w.id = :workshop_id order by w.id limit 1",
        "select w.id, (select max(x.client_name) from interventions x where x.client_name = w.name) as a from workshops w where w.id = :workshop_id order by w.id limit 1",
        "select w.id, x.client_name from workshops w join interventions x on x.client_name = w.name where w.id = :workshop_id order by w.id limit 1",
    ] {
        let (found, text) = by(body);
        assert_eq!(found, ["interventions.client_name = workshops.name"], "{body}");
        assert!(
            text.contains("views that reach a table by a value, not by a reference, a parameter or the account: v")
                && text
                    .contains("  by value: interventions.client_name = workshops.name (no reference links these rows"),
            "{text}"
        );
        assert!(
            report::access_json(&p_json(body))
                .contains(",\"by_value\":[\"interventions.client_name = workshops.name\"]")
        );
    }
    // Par une clé : rien à dire.
    for body in [
        "select w.id, array(select x.client_name from interventions x where x.workshop_id = w.id order by x.id limit 3) as a from workshops w where w.id = :workshop_id order by w.id limit 1",
        "select w.id, x.client_name from workshops w join interventions x on x.workshop_id = w.id where w.id = :workshop_id order by w.id limit 1",
        "select x.id, x.client_name from interventions x where x.workshop_id = :workshop_id order by x.id limit 5",
    ] {
        let (found, text) = by(body);
        assert!(found.is_empty() && !text.contains("by value"), "{body}: {found:?}");
    }
}

fn p_json(body: &str) -> lingot_check::ir::Program {
    ok(&[
        SCHEMA,
        &format!("view v(workshop_id id) as {body};\npolicy v: in_workshop(:workshop_id);"),
    ])
}

// --- Débit : notes, place de la limite ---------------------------------------

const HITS: &str = "
table hits (id id primary key, code text not null, n int not null default 0, unique (code));
";

#[test]
fn a_wide_limit_a_useless_failures_and_a_free_series_bound_get_a_note() {
    let p = ok(&[
        SCHEMA,
        HITS,
        "view big(code text) returns one as select h.id from hits h where h.code = :code;
policy big: public limit 100000 per interval '1 day';
view small(code text) returns one as select h.id from hits h where h.code = :code;
policy small: public limit 16 per interval '1 day';
view brisk(code text) returns one as select h.id from hits h where h.code = :code;
policy brisk: public limit 60 per interval '1 minute';
view listed(code text) as select h.id from hits h where h.code = :code order by h.id limit 5;
policy listed: public limit 10 failures per interval '10 minutes';
view pn(n int = 11) as
  select w.id, array(select g.value as back, count(x.id) as n from generate_series(0, :n) g
    left join interventions x on x.workshop_id = w.id and x.day = today() - g.value
    group by g.value order by g.value limit 100) as s
  from workshops w order by w.id limit 100 scan (workshops);
policy pn: public;",
    ]);
    let notes = report::declared_notes(&p);
    assert_eq!(notes.len(), 3, "{notes:#?}");
    // A-M2 : au-delà de seize appels, le compte se tient par périodes ; la
    // note paraît quand la période dépasse la minute.
    assert!(
        notes[0].starts_with(
            "the limit of view `big` (`limit 100000 per interval '1 day'`) is counted by periods of 47 minutes"
        ) && notes[0].contains("never more than 100000 calls in the window"),
        "{}",
        notes[0]
    );
    // A-m4 : `failures` sur une liste ne compte rien ; la ligne proposée compile.
    assert!(notes[1].contains("view `listed` counts `failures`"), "{}", notes[1]);
    let line = quoted(&notes[1], "policy listed: ");
    assert_eq!(line, "policy listed: public limit 10 per interval '10 minutes';");
    // A-m5 : la borne d'une suite est un paramètre, sur une vue `public`.
    assert!(
        notes[2].contains("view `pn` is `public`") && notes[2].contains("`:n`"),
        "{}",
        notes[2]
    );
    let guard = quoted(&notes[2], "check :n ");
    assert_eq!(guard, "check :n between 0 and 31 else 'bad_n'");
    // La garde proposée compile et fait taire la note ; des bornes
    // littérales aussi, et le plan dit alors le nombre de valeurs.
    let pn = |head: &str, last: &str| {
        format!(
            "view pn(n int = 11) as {head}
  select w.id, array(select g.value as back, count(x.id) as n from generate_series(0, {last}) g
    left join interventions x on x.workshop_id = w.id and x.day = today() - g.value
    group by g.value order by g.value limit 100) as s
  from workshops w order by w.id limit 100 scan (workshops);
policy pn: public;"
        )
    };
    assert!(report::declared_notes(&ok(&[SCHEMA, &pn(guard, ":n")])).is_empty());
    let p = ok(&[SCHEMA, &pn("", "11")]);
    assert!(report::declared_notes(&p).is_empty());
    let plan = report::explain_text(&report::explain(&p, "pn").unwrap());
    assert!(
        plan.contains("Series generate_series(0, 11), at most 1000 values (12 here)"),
        "{plan}"
    );
    let plan = report::explain_text(&report::explain(&ok(&[SCHEMA, &pn("", ":n")]), "pn").unwrap());
    assert!(plan.contains("at most 1000 values"), "{plan}");
}

#[test]
fn a_misplaced_limit_says_where_to_write_it_with_the_line() {
    let action = "action bump(code text) as begin update hits set n = n + 1 where code = :code; end;\n";
    // Après `unscoped` : la ligne entière, dans l'ordre.
    let (msg, fix) = one(
        &[
            HITS,
            action,
            "policy bump: public unscoped (hits) limit 10 failures per interval '1 minute';",
        ],
        "E0101",
    );
    assert!(msg.contains("unexpected `limit` after `unscoped (...)`"), "{msg}");
    let line = quoted(&fix, "policy bump: ");
    assert_eq!(
        line,
        "policy bump: public limit 10 failures per interval '1 minute' unscoped (hits);"
    );
    ok(&[HITS, action, line]);
    // Une règle écrite, un texte, `by account` : recopiés tels quels.
    let (_, fix) = one(
        &[
            SCHEMA,
            HITS,
            "action bump(w id, code text) as begin update hits set n = n + 1 where code = :code; end;
policy bump: in_workshop(:w) or exists (select 1 from workshops x where x.id = :w and x.name = 'it''s') unscoped (hits) limit 10 per interval '1 minute' by account;",
        ],
        "E0101",
    );
    let line = quoted(&fix, "policy bump: ");
    assert!(
        line.ends_with("x.name = 'it''s') limit 10 per interval '1 minute' by account unscoped (hits);"),
        "{line}"
    );
    ok(&[
        SCHEMA,
        HITS,
        "action bump(w id, code text) as begin update hits set n = n + 1 where code = :code; end;\n",
        line,
    ]);
    // Sur une page, sur un téléchargement : la limite est celle de la vue.
    let view = "view by_code(code text) returns one as select h.id from hits h where h.code = :code;\npolicy by_code: public;\n";
    for (decl, what) in [
        (
            "page \"/c/{code}\" (code text) load one = by_code(code => :code) limit 10 per interval '1 minute' render \"c.html\";",
            "page",
        ),
        (
            "page \"/c/{code}\" (code text) load one = by_code(code => :code) render \"c.html\" limit 10 per interval '1 minute';",
            "page",
        ),
        (
            "download \"/c/{code}.csv\" (code text) from by_code(code => :code) as csv limit 10 per interval '1 minute';",
            "download",
        ),
    ] {
        let errs = check(&set(&[HITS, view, decl])).errors;
        let e = errs
            .iter()
            .find(|e| e.code == "E0101")
            .unwrap_or_else(|| panic!("{errs:#?}"));
        assert_eq!(
            e.message,
            format!("unexpected `limit`: a {what} declares no limit of its own")
        );
        assert!(
            e.fix
                .contains("`policy by_code: <rule of by_code> limit 10 per interval '1 minute';`")
                && e.fix.contains("before `unscoped`"),
            "{}",
            e.fix
        );
    }
    ok(&[
        HITS,
        "view by_code(code text) returns one as select h.id from hits h where h.code = :code;
policy by_code: public limit 10 per interval '1 minute';",
    ]);
}

/// A-m4 : une correction d'E0305 qui récrit la règle garde sa limite.
#[test]
fn a_fix_that_rewrites_a_policy_keeps_its_limit() {
    // `unscoped` sans objet : la ligne proposée perdait la limite.
    let reads = "action peek(code text) as begin let n = select count(*) from hits h where h.code = :code; end;\n";
    let (_, fix) = one(
        &[
            HITS,
            reads,
            "policy peek: public limit 10 per interval '1 minute' unscoped (hits);",
        ],
        "E0305",
    );
    let line = quoted(&fix, "policy peek: ");
    assert_eq!(line, "policy peek: public limit 10 per interval '1 minute';");
    ok(&[HITS, reads, line]);
    // Une écriture non couverte : la dérogation proposée porte la limite, à
    // sa place, et compile.
    let writes = "action bump(code text) as begin update hits set n = n + 1 where code = :code; end;\n";
    let (_, fix) = one(
        &[
            HITS,
            writes,
            "policy bump: public limit 10 failures per interval '1 minute';",
        ],
        "E0305",
    );
    let line = quoted(&fix, "policy bump: public");
    assert_eq!(
        line,
        "policy bump: public limit 10 failures per interval '1 minute' unscoped (hits);"
    );
    ok(&[HITS, writes, line]);
}

// --- A-m8, A-m9 ----------------------------------------------------------------

const LISTS: &str = "
table parcels (id id primary key, code text not null, place text not null, unique (code));
view codes(q text = null) as select p.code from parcels p order by p.code, p.id page 2 scan (parcels);
policy codes: public;
view places() as select p.place from parcels p order by p.place, p.id page 2 scan (parcels);
policy places: public;
";

fn login() -> (String, String) {
    (
        "login.html".into(),
        "<form lingot-action=\"auth_login\"><label>Email <input name=\"email\"></label><label>Password <input type=\"password\" name=\"password\"></label><button>ok</button></form>".into(),
    )
}

fn page(decl: &str) -> Vec<lingot_syntax::Diagnostic> {
    check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![(
            "app.lingot".into(),
            format!("{LISTS}{decl}\npage \"/login\" () render \"login.html\";"),
        )],
        templates: vec![
            login(),
            (
                "two.html".into(),
                "<p>{{#each list.rows as c}}{{c.code}}{{/each}}{{#each found.rows as c}}{{c.place}}{{/each}}</p>"
                    .into(),
            ),
        ],
        ..Default::default()
    })
    .errors
}

#[test]
fn the_fix_for_the_cursor_of_a_second_list_compiles() {
    // Les trois fautes du testeur sur la seconde liste : un nom sans
    // suffixe, un `int`, un littéral. La correction nommait `cursor`, déjà
    // pris par la première : appliquée, elle menait à une seconde E0212.
    for (params, arg) in [
        ("cursor text = null, curseur text = null", ":curseur"),
        ("cursor text = null, n int = 0", ":n"),
        ("cursor text = null", "'abc'"),
    ] {
        let errs = page(&format!(
            "page \"/two\" ({params}) load list = codes(cursor => :cursor) load found = places(cursor => {arg}) render \"two.html\";"
        ));
        let e = errs
            .iter()
            .find(|e| e.code == "E0212")
            .unwrap_or_else(|| panic!("{errs:#?}"));
        assert!(
            e.fix
                .starts_with("declare `found_cursor text = null` on the page and pass `cursor => :found_cursor`"),
            "{arg}: {}",
            e.fix
        );
    }
    let fixed = page(
        "page \"/two\" (cursor text = null, found_cursor text = null) load list = codes(cursor => :cursor) load found = places(cursor => :found_cursor) render \"two.html\";",
    );
    assert!(fixed.is_empty(), "{fixed:#?}");
    // La première liste garde la correction d'avant.
    let errs = page("page \"/two\" (c text = null) load list = codes(cursor => :c) render \"two.html\";");
    assert!(
        errs.iter()
            .any(|e| e.code == "E0212" && e.fix.starts_with("declare `cursor text = null`")),
        "{errs:#?}"
    );
    // Le message nomme le paramètre écrit, pas `:cursor`.
    let errs = page(
        "page \"/two\" (cursor text = null, found_cursor text = null) load found = places(cursor => :cursor) load list = codes(q => :found_cursor, cursor => :found_cursor) render \"two.html\";",
    );
    assert!(
        errs.iter().any(
            |e| e.message == "`:found_cursor` is passed to `q` as well as to `cursor`"
                && e.fix.contains("`:found_cursor` carries only the position")
        ),
        "{errs:#?}"
    );
}

/// A-m9 : la seconde voie (`unscoped (<conteneur>)`) ne compilait pas collée
/// telle quelle. Seule la forme prouvée est proposée.
#[test]
fn a_copied_invitation_offers_only_the_form_that_compiles() {
    let (msg, fix) = one(
        &[
            SCHEMA,
            "
enum member_role ('member', 'manager');
table teams (id id primary key, name text not null);
table seats (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id references auth_user(id) on delete cascade,
  role member_role not null default 'member',
  unique (user_id)
);
predicate manages(team_id id) as
  exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id and m.role = 'manager')
  or is_admin();
predicate in_team(team_id id) as
  exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id) or is_admin();
table invitations (id id primary key, team_id id not null references teams(id) on delete cascade, role member_role not null default 'member', token text not null, expires_at timestamp not null, unique (token));
action invite_member(team_id id) as
begin
  let token = random_token();
  insert into invitations (team_id, role, token, expires_at) values (:team_id, 'member', :token, now() + interval '7 days');
  return :token as token;
end;
policy invite_member: manages(:team_id);
action accept_invite(token text) as
begin
  let n = insert into seats (team_id, user_id, role) select i.team_id, session.user_id, i.role from invitations i where i.token = :token and i.expires_at > now();
  check :n = 1 else 'bad_invite' status 404;
  delete from invitations where token = :token;
end;
policy accept_invite: authenticated;
action rename_team(team_id id, name text) as begin update teams set name = :name where id = :team_id; end;
policy rename_team: manages(:team_id);
view team_seats(team_id id) as select m.id, m.role from seats m where m.team_id = :team_id order by m.id limit 100;
policy team_seats: in_team(:team_id);
",
        ],
        "E0305",
    );
    assert!(msg.contains("found by the token"), "{msg}");
    assert!(fix.starts_with("keep the invitation in `seats` itself"), "{fix}");
    assert!(fix.ends_with("(`lingot://recettes/roles`)"), "{fix}");
    assert!(!fix.contains("unscoped ("), "{fix}");
}

// --- B-m3 --------------------------------------------------------------------

const SALES: &str = "
table sales (id id primary key, label text not null, amount int not null);
view sales() as select s.id, s.label, s.amount from sales s order by s.id limit 200 scan (sales);
policy sales: public;
page \"/\" () load sales = sales() render \"home.html\";
";

fn home(body: &str) -> Vec<lingot_syntax::Diagnostic> {
    check(&SourceSet {
        toml: Some(format!("{TOML}[ui]\nprimary = \"indigo\"\n")),
        files: vec![(
            "app.lingot".into(),
            format!("{SALES}page \"/login\" () render \"login.html\";"),
        )],
        templates: vec![
            (
                "home.html".into(),
                format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Sales</title></head><body><h1>Sales</h1>{body}</body></html>"),
            ),
            (
                "login.html".into(),
                format!(
                    "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1>{}</body></html>",
                    login().1
                ),
            ),
        ],
        ..Default::default()
    })
    .errors
}

#[test]
fn a_chart_is_refused_in_a_phrase_element_and_in_an_inert_container() {
    let figure = "<figure ui=\"chart bar\" lang=\"en\" aria-label=\"Sales\" data-chart-labels=\"Product|Sales|Data|No sale yet\">{{#each sales.rows as s}}<data data-x=\"{{s.label}}\" data-y=\"{{s.amount}}\"></data>{{/each}}</figure>";
    let spark = "<span ui=\"chart sparkline\" aria-label=\"Sales, rising\">{{#each sales.rows as s}}<data data-y=\"{{s.amount}}\"></data>{{/each}}</span>";
    let wrap = |open: &str, inner: &str, close: &str| format!("<div>{open}{inner}{close}</div>");
    for (open, close, e) in [
        ("<em>", "</em>", "em"),
        ("<small>", "</small>", "small"),
        ("<a href=\"/\">", "</a>", "a"),
        ("<pre>", "</pre>", "pre"),
        ("<dl><dt>", "</dt><dd>x</dd></dl>", "dt"),
    ] {
        let errs = home(&wrap(open, figure, close));
        assert_eq!(errs.len(), 1, "{e}: {errs:#?}");
        assert_eq!(
            (errs[0].code, errs[0].message.as_str()),
            ("E0549", format!("a `<figure ui=\"chart\">` inside `<{e}>`").as_str())
        );
        assert!(
            errs[0].fix.contains(&format!("after the closing `</{e}>`")),
            "{}",
            errs[0].fix
        );
        // Un sparkline y reste admis, comme du texte.
        let errs = home(&wrap(open, spark, close));
        assert!(errs.is_empty(), "{e}: {errs:#?}");
    }
    // Jamais affiché : la figure comme le sparkline.
    for (e, why) in [("template", "out of the page"), ("noscript", "only without scripts")] {
        for chart in [figure, spark] {
            let errs = home(&format!("<{e}>{chart}</{e}>"));
            assert_eq!(errs.len(), 1, "{e}: {errs:#?}");
            assert_eq!(
                (errs[0].code, errs[0].message.as_str()),
                ("E0549", format!("a `ui=\"chart\"` inside `<{e}>`").as_str())
            );
            assert!(errs[0].fix.contains(why), "{}", errs[0].fix);
        }
    }
    // La correction dite : après l'élément.
    assert!(home(&format!("<p><em>Sales</em></p>{figure}")).is_empty());
}
