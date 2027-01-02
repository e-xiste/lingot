//! Présélection par trigrammes d'un parcours filtré par `contains` (15
//! décembre 2026), sans serveur. Chaque vue est jouée deux fois, avec son
//! plan et avec le même plan sans présélection : mêmes lignes, mêmes
//! curseurs, page après page, pour des motifs absents, rares, fréquents,
//! courts, vides, accentués. L'index suit les écritures, et un motif absent
//! ne lit plus la table.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, ViewResult};
use lingot_store::Store;

const TOML: &str = "name = \"tri\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[operator]\ntoken_env = \"OPERATOR_TOKEN\"\nheader = \"X-Operator-Token\"\n";

const SOURCE: &str = "
enum state ('open', 'done');
table kinds (
  id id primary key,
  name text not null
);
table people (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  name text not null,
  unique (user_id)
);
table visits (
  id id primary key,
  client_id id not null references auth_user(id) on delete restrict,
  kind_id id not null references kinds(id) on delete restrict,
  at int not null,
  state state not null default 'open',
  label text not null,
  note text
);
page \"/login\" () render \"login.html\";

action add_kind(name text) as begin
  let k = insert into kinds (name) values (:name) returning id;
  return :k as id;
end;
policy add_kind: operator;

action add_person(user_id id, name text) as begin
  insert into people (user_id, name) values (:user_id, :name);
end;
policy add_person: operator;

action add_visit(client_id id, kind_id id, at int, state state, label text, note text = null) as begin
  let v = insert into visits (client_id, kind_id, at, state, label, note)
    values (:client_id, :kind_id, :at, :state, :label, :note) returning id;
  return :v as id;
end;
policy add_visit: operator;

action relabel(id id, label text) as begin
  update visits set label = :label where id = :id;
end;
policy relabel: operator;

action drop_visit(id id) as begin
  delete from visits where id = :id;
end;
policy drop_visit: operator;

-- Trois colonnes, trois tables : la table menante, une table jointe par sa
-- clé, une autre par une colonne unique.
view listed(q text = null) as
  select v.id, v.label, k.name as kind, p.name as person
  from visits v
    join kinds k on k.id = v.kind_id
    join people p on p.user_id = v.client_id
  where (:q is null or contains(lower(v.label), lower(:q)) or contains(lower(k.name), lower(:q))
    or contains(unaccent(p.name), unaccent(:q)))
  order by v.at, v.id page 7;
policy listed: operator;

-- Égalité sur une énumération : elle ne borne pas. Ordre décroissant.
view by_state(state state, q text) as
  select v.id, v.label from visits v
  where v.state = :state and contains(v.label, :q)
  order by v.at desc, v.id desc page 5;
policy by_state: operator;

-- Ordre de la clé primaire, colonne facultative, textes longs.
view noted(q text) as
  select v.id from visits v
  where contains(v.note, :q)
  order by v.id page 6;
policy noted: operator;

view counted(q text) returns one as
  select count(*) as n from visits v
  where contains(lower(v.label), lower(:q));
policy counted: operator;

-- Bornée par le compte : pas de présélection.
view mine(q text) as
  select v.id from visits v
  where v.client_id = session.user_id and contains(v.label, :q)
  order by v.at, v.id page 5;
policy mine: authenticated;

-- Compte et page dans une seule réponse (#46) : une ligne extérieure, deux
-- sous-requêtes bornées par une égalité et filtrées par le même texte.
view kind_page(kind id, q text, size int = null, page int = null) returns one as
  select (select count(*) from visits n where n.kind_id = k.id and contains(lower(n.label), lower(:q))) as count,
         array(select v.id, v.label from visits v
               where v.kind_id = k.id and contains(lower(v.label), lower(:q))
               order by v.at desc, v.id
               limit coalesce(:size, 25) max 100
               offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)) as rows
  from kinds k where k.id = :kind;
policy kind_page: operator;

-- La même sous-requête pour chaque ligne d'une liste : pas de présélection.
view kind_counts(q text) as
  select k.id, (select count(*) from visits n where n.kind_id = k.id and contains(n.label, :q)) as n
  from kinds k order by k.id limit 20;
policy kind_counts: operator;
";

const NOW: i64 = 1_800_000_000_000_000;

struct App {
    p: Program,
    store: Store,
    _dir: std::path::PathBuf,
}

fn program() -> Program {
    program_of(SOURCE)
}

fn program_of(source: &str) -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), source.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn app(name: &str) -> App {
    app_of(name, program())
}

fn app_of(name: &str, p: Program) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-exec-tri-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    App { p, store, _dir: dir }
}

fn t(s: &str) -> Value {
    Value::text(s)
}

fn id(v: &[Value]) -> u64 {
    match v[0] {
        Value::Id(i) => i,
        ref x => panic!("{x:?}"),
    }
}

/// La vue sans sa présélection : le parcours d'avant.
fn plain(v: &View) -> View {
    let mut v = v.clone();
    for s in &mut v.query.steps {
        s.prefilter = None;
    }
    v
}

impl App {
    fn user(&self, email: &str) -> u64 {
        self.store
            .write(true, |w| {
                lingot_exec::auth::create_user(w, &self.p.schema, email, "h", NOW)
            })
            .unwrap()
    }
    fn act(&self, name: &str, params: &[Value]) -> Vec<Value> {
        let a = &self.p.actions[self.p.action(name).unwrap()];
        self.store
            .write(true, |w| {
                lingot_exec::run_action_operator(&self.p.schema, w, a, params.to_vec(), NOW, NOW)
            })
            .unwrap()
    }
    fn many(&self, name: &str, rows: &[Vec<Value>]) {
        let a = &self.p.actions[self.p.action(name).unwrap()];
        self.store
            .write(true, |w| {
                for r in rows {
                    lingot_exec::run_action_operator(&self.p.schema, w, a, r.clone(), NOW, NOW)?;
                }
                Ok::<(), ExecError>(())
            })
            .unwrap();
    }
    fn page(&self, v: &View, params: &[Value], cursor: Option<&str>) -> ViewResult {
        let r = self.store.read().unwrap();
        lingot_exec::run_view_operator(&self.p.schema, &r, v, params, cursor, NOW).unwrap()
    }
    /// Joue la vue avec et sans présélection, page après page, puis à
    /// rebours depuis la dernière page ; rend les lignes et les lectures
    /// de la première page (avec, sans).
    fn same(&self, view: &str, params: &[Value]) -> (Vec<Vec<Value>>, u64, u64) {
        let with = &self.p.views[self.p.view(view).unwrap()];
        assert!(
            with.query.steps.iter().any(|s| s.prefilter.is_some()),
            "view `{view}` has no preselection"
        );
        let without = plain(with);
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut first = None;
        let mut back = None;
        loop {
            let a = self.page(with, params, cursor.as_deref());
            let b = self.page(&without, params, cursor.as_deref());
            assert_eq!(a.rows, b.rows, "{view} {params:?} at {cursor:?}");
            assert_eq!(a.next_cursor, b.next_cursor, "{view} {params:?}");
            assert_eq!(a.prev_cursor, b.prev_cursor, "{view} {params:?}");
            first.get_or_insert((a.rows_read, b.rows_read));
            all.extend(a.rows);
            if a.prev_cursor.is_some() {
                back = a.prev_cursor.clone();
            }
            match a.next_cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        // À rebours, depuis la dernière page.
        while let Some(c) = back {
            let c = format!("{}{c}", lingot_exec::BEFORE);
            let a = self.page(with, params, Some(&c));
            let b = self.page(&without, params, Some(&c));
            assert_eq!(a.rows, b.rows, "{view} {params:?} before {c}");
            assert_eq!(a.prev_cursor, b.prev_cursor);
            back = a.prev_cursor;
        }
        let (ra, rb) = first.unwrap();
        (all, ra, rb)
    }
}

const FIRST: [&str; 12] = [
    "Éléonore",
    "Jean",
    "Marie",
    "Zoé",
    "Ana",
    "Björn",
    "Chloé",
    "Luc",
    "Noël",
    "Inès",
    "Paul",
    "Óscar",
];
const LAST: [&str; 10] = [
    "Petit", "Martin", "Durand", "Lefèvre", "Müller", "Nguyễn", "Garcia", "Dupont", "Roux", "Zzyzx",
];
const KINDS: [&str; 6] = ["Coupe", "Couleur", "Massage", "Épilation", "Soin du visage", "Barbe"];

/// Remplit : 120 personnes, 6 genres, `n` visites. Suite fixe, sans hasard.
fn fill(a: &App, n: u64) {
    let kinds: Vec<u64> = KINDS.iter().map(|k| id(&a.act("add_kind", &[t(k)]))).collect();
    let mut users = Vec::new();
    let mut rows = Vec::new();
    for i in 0..120u64 {
        let u = a.user(&format!("u{i}@example.org"));
        // Un seul « Zzyzx » : le motif rare.
        let last = if i == 77 { LAST[9] } else { LAST[(i % 9) as usize] };
        let name = format!("{} {last}", FIRST[(i % 12) as usize]);
        rows.push(vec![Value::Id(u), t(&name)]);
        users.push((u, name));
    }
    a.many("add_person", &rows);
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut rows = Vec::new();
    for i in 0..n {
        let (u, name) = &users[(next() % 120) as usize];
        let kind = kinds[(next() % 6) as usize];
        let state = Value::Enum((next() % 2) as u8);
        let label = format!("{} n°{}", name.to_uppercase(), i % 37);
        let note = match i % 11 {
            0 => Value::Null,
            1 => t(""),
            // Trop long pour être découpé en trigrammes.
            2 if i % 5 == 0 => t(&format!("{} aiguille {}", "foin ".repeat(300), i)),
            _ => t(&format!("rappel {} pour {name}", i % 50)),
        };
        rows.push(vec![
            Value::Id(*u),
            Value::Id(kind),
            Value::Int((next() % 500) as i64),
            state,
            t(&label),
            note,
        ]);
    }
    for chunk in rows.chunks(500) {
        a.many("add_visit", chunk);
    }
}

const QUERIES: [&str; 22] = [
    "zzzz",
    "Zzyzx",
    "zzyzx",
    "petit",
    "PETIT",
    "pet",
    "pe",
    "p",
    "",
    "é",
    "eleonore",
    "Éléonore",
    "nguyen",
    "Nguyễn",
    "coupe",
    "soin du",
    "n°3",
    "n°36",
    "müller",
    "x",
    "aiguille 110",
    "rappel 49 pour zoé",
];

#[test]
fn a_preselected_view_renders_the_same_pages_as_its_scan() {
    let a = app("same");
    fill(&a, 3000);
    let mut some = 0;
    for q in QUERIES {
        let (rows, _, _) = a.same("listed", &[t(q)]);
        some += rows.len();
        for state in 0..2 {
            a.same("by_state", &[Value::Enum(state), t(q)]);
            a.same("by_state", &[Value::Enum(state), t(&q.to_uppercase())]);
        }
        a.same("noted", &[t(q)]);
        a.same("counted", &[t(q)]);
    }
    assert!(some > 3000, "the queries find rows");
    // Sans recherche : la liste entière, comme avant.
    let (rows, with, without) = a.same("listed", &[Value::Null]);
    assert_eq!(rows.len(), 3000);
    assert_eq!(with, without);
}

#[test]
fn an_absent_or_rare_text_no_longer_reads_the_table() {
    let a = app("reads");
    fill(&a, 3000);
    // Absent : quelques clés d'index, aucune ligne.
    let (rows, with, without) = a.same("listed", &[t("qqqq")]);
    assert!(rows.is_empty());
    assert!(with < 40, "{with} rows read");
    assert!(without >= 3000, "{without} rows read");
    // Rare, trouvé par une table jointe (une personne sur 120).
    let (rows, with, without) = a.same("listed", &[t("zzyzx")]);
    assert!(!rows.is_empty() && rows.len() < 60, "{}", rows.len());
    assert!(with * 4 < without, "{with} against {without}");
    // Rare, dans la colonne de la table menante, sous une égalité d'énumération.
    let (rows, with, without) = a.same("by_state", &[Value::Enum(0), t("ZZYZX n°3")]);
    assert!(rows.len() < 20);
    assert!(with * 4 < without, "{with} against {without}");
    // Fréquent : le parcours, comme avant, à quelques clés d'index près.
    let (_, with, without) = a.same("listed", &[t("e")]);
    assert!(with <= without + 64, "{with} against {without}");
    // Agrégat sur un motif absent.
    let (rows, with, _) = a.same("counted", &[t("qqqq")]);
    assert_eq!(rows, [[Value::Int(0)]]);
    assert!(with < 20, "{with} rows read");
}

#[test]
fn the_trigram_index_follows_writes() {
    let a = app("writes");
    fill(&a, 600);
    let (before, _, _) = a.same("listed", &[t("framboise")]);
    assert!(before.is_empty());
    let target = id(&a.same("listed", &[t("zzyzx")]).0[0]);
    a.act("relabel", &[Value::Id(target), t("Tarte à la FRAMBOISE")]);
    let (rows, with, _) = a.same("listed", &[t("framboise")]);
    assert_eq!(rows.len(), 1);
    assert_eq!(id(&rows[0]), target);
    assert!(with < 40, "{with} rows read");
    // L'ancien libellé n'y mène plus ; la personne, si.
    let (rows, _, _) = a.same("by_state", &[Value::Enum(0), t("ZZYZX")]);
    let (more, _, _) = a.same("by_state", &[Value::Enum(1), t("ZZYZX")]);
    assert!(rows.iter().chain(&more).all(|r| id(r) != target));
    assert!(a.same("listed", &[t("zzyzx")]).0.iter().any(|r| id(r) == target));
    a.act("drop_visit", &[Value::Id(target)]);
    assert!(a.same("listed", &[t("framboise")]).0.is_empty());
    // Reconstruit (import, migration), l'index rend les mêmes pages, et plus
    // aucun texte récent n'attend.
    let visits = &a.p.schema.tables[a.p.schema.table("visits").unwrap()];
    let rows = {
        let r = a.store.read().unwrap();
        let mut out: Vec<(u64, Vec<u8>)> = Vec::new();
        lingot_store::Reader::scan(
            &r,
            visits.tree,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            &mut |k, v| {
                out.push((u64::from_be_bytes(k.try_into().unwrap()), v.to_vec()));
                Ok(true)
            },
        )
        .unwrap();
        out
    };
    let before: Vec<_> = QUERIES.iter().map(|q| a.same("listed", &[t(q)]).0).collect();
    a.store
        .write(true, |w| lingot_store::search::rebuild(w, visits, &rows))
        .unwrap();
    let after: Vec<_> = QUERIES.iter().map(|q| a.same("listed", &[t(q)]).0).collect();
    assert!(before == after, "a rebuilt index renders other pages");
    assert_eq!(visits.searches.len(), 2, "label and note");
    let r = a.store.read().unwrap();
    for def in &visits.searches {
        assert_eq!(r.len(lingot_store::grams::recent_tree(def)).unwrap(), 0);
        assert!(r.len(def.tree).unwrap() > 0);
    }
}

/// Les écritures posent une clé par ligne, et les textes récents sont versés
/// dans les listes par paquets : l'index ne grossit pas d'une page par
/// trigramme à chaque écriture.
#[test]
fn recent_texts_are_merged_in_batches() {
    let a = app("merge");
    fill(&a, 1500);
    let visits = &a.p.schema.tables[a.p.schema.table("visits").unwrap()];
    let label = visits.searches.iter().find(|d| d.cols == [5]).unwrap();
    let r = a.store.read().unwrap();
    let recent = r.len(lingot_store::grams::recent_tree(label)).unwrap();
    assert_eq!(recent, 1500 - lingot_store::grams::MERGE_AT);
    drop(r);
    // Une ligne versée puis modifiée : son nouveau texte est trouvé, et
    // l'ancien n'est plus rendu, bien que ses entrées restent dans les listes.
    let (rows, _, _) = a.same("listed", &[t("n°0")]);
    let first = id(&rows[0]);
    a.act("relabel", &[Value::Id(first), t("Cassis")]);
    assert!(a.same("listed", &[t("cassis")]).0.iter().any(|r| id(r) == first));
    assert!(
        a.same("by_state", &[Value::Enum(0), t("n°0")])
            .0
            .iter()
            .all(|r| id(r) != first)
    );
    assert!(
        a.same("by_state", &[Value::Enum(1), t("n°0")])
            .0
            .iter()
            .all(|r| id(r) != first)
    );
}

/// Des modifications éparses sur plusieurs tranches d'`id` (#42) : les textes
/// versés passent par les petites listes de leur tranche, puis dans les
/// grandes ; à chaque étape, la vue rend les mêmes pages que son parcours.
#[test]
fn scattered_updates_go_through_the_small_lists() {
    use lingot_store::grams::{MERGE_AT, PROMOTE, SLICE_BITS, young_count_key};
    use lingot_store::schema::TREE_META;
    const SLICES: u64 = 4;
    let a = app("scattered");
    fill(&a, 300);
    let visits = &a.p.schema.tables[a.p.schema.table("visits").unwrap()];
    let label = visits.searches.iter().find(|d| d.cols == [5]).unwrap();
    // 300 visites dans chaque tranche : la suite des `id` saute.
    let mut ids: Vec<u64> = a.same("listed", &[t("")]).0.iter().map(|r| id(r)).collect();
    assert_eq!(ids.len(), 300);
    for slice in 1..SLICES {
        a.store
            .write(true, |w| {
                w.put(TREE_META, b"seq:visits", &((slice << SLICE_BITS) + 7).to_le_bytes())
            })
            .unwrap();
        for i in 0..300u64 {
            let text = t(&format!("départ {i} tranche {slice}"));
            let row = [
                Value::Id(1),
                Value::Id(1),
                Value::Int(i as i64),
                Value::Enum(0),
                text,
                Value::Null,
            ];
            ids.push(id(&a.act("add_visit", &row)));
        }
    }
    assert_eq!(ids.last().map(|i| i >> SLICE_BITS), Some(SLICES - 1));
    // Compte des petites listes de chaque tranche ; `None` : vides.
    let young = |a: &App| -> Vec<Option<u64>> {
        let r = a.store.read().unwrap();
        (0..SLICES)
            .map(|s| {
                let (mut k, mut v) = (Vec::new(), Vec::new());
                young_count_key(s, &mut k);
                lingot_store::Reader::get(&r, label.tree, &k, &mut v)
                    .unwrap()
                    .then(|| u64::from_be_bytes(v.as_slice().try_into().unwrap()))
            })
            .collect()
    };
    let queries = [
        "zzyzx",
        "départ 7",
        "tranche 2",
        "mangue",
        "mangue 3",
        "goyave",
        "ma",
        "é",
        "qqqq",
    ];
    let compare = |a: &App| {
        for q in queries {
            a.same("listed", &[t(q)]);
            a.same("by_state", &[Value::Enum(0), t(q)]);
        }
    };
    assert!(
        young(&a).iter().any(Option::is_some),
        "a small batch goes to the small lists"
    );
    compare(&a);
    // Un texte change à chaque tour, jusqu'à ce que chaque tranche soit passée
    // dans les grandes listes. Une ligne changée deux fois avant d'être versée
    // ne compte qu'une fois : la borne est large.
    let rounds = 4 * SLICES * (PROMOTE + MERGE_AT) / ids.len() as u64;
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut promoted = [false; SLICES as usize];
    let mut last = young(&a);
    for round in 0..rounds {
        if promoted == [true; SLICES as usize] {
            break;
        }
        // Ordre mêlé à chaque tour (suite fixe) : à égalité, la tranche la plus
        // basse se verse d'abord, et un ordre régulier ferait toujours
        // attendre la dernière.
        for i in (1..ids.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ids.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        let fruit = ["mangue", "goyave", "papaye"][(round % 3) as usize];
        for part in ids.chunks(100) {
            let rows: Vec<Vec<Value>> = part
                .iter()
                .map(|i| vec![Value::Id(*i), t(&format!("{fruit} {} {round}", i % 50))])
                .collect();
            a.many("relabel", &rows);
            let now = young(&a);
            for s in 0..SLICES as usize {
                promoted[s] |= now[s] < last[s];
                assert!(now[s].is_none_or(|n| n < PROMOTE));
            }
            last = now;
        }
        if round % 4 == 0 {
            compare(&a);
        }
    }
    assert_eq!(promoted, [true; SLICES as usize], "each slice reaches the large lists");
    compare(&a);
    // Rare et absent restent bornés, petites listes comprises.
    let (rows, with, without) = a.same("listed", &[t("qqqq")]);
    assert!(rows.is_empty() && with < 60, "{with} rows read against {without}");
}

#[test]
fn a_view_bounded_by_the_account_keeps_its_plan() {
    let p = program();
    let v = &p.views[p.view("mine").unwrap()];
    // Règle changée le 26 décembre 2026 (issue #41) : bornée par le compte,
    // la vue reprend l'index de `visits.label` qu'une vue non bornée demande
    // déjà ; son plan (accès, ordre, page) ne change pas, et aucun index
    // n'est créé pour elle.
    assert!(matches!(
        v.query.steps[0].prefilter.as_ref().map(|p| p.terms.as_slice()),
        Some([lingot_check::ir::PreTerm::Own { all: false, .. }])
    ));
    // Une colonne cherchée par aucune vue non bornée n'a pas d'index.
    let people = &p.schema.tables[p.schema.table("people").unwrap()];
    assert_eq!(people.searches.len(), 1);
    assert!(people.searches[0].tri);
}

/// Issue #41 : la vue bornée par le compte rend, avec la présélection
/// reprise, exactement les pages du parcours du compte, curseurs compris.
#[test]
fn a_view_bounded_by_the_account_preselects_without_changing_its_pages() {
    let a = app("mine");
    fill(&a, 3000);
    let with = &a.p.views[a.p.view("mine").unwrap()];
    let without = plain(with);
    let r = a.store.read().unwrap();
    let run = |v: &View, user: u64, q: &str, cursor: Option<&str>| {
        lingot_exec::run_view_sized(
            &a.p.schema,
            &r,
            v,
            &[t(q)],
            lingot_exec::Caller::User(Some(user)),
            cursor,
            None,
            NOW,
        )
        .unwrap()
    };
    // Les comptes sont créés en premier : 1 à 120.
    let mut seen = 0usize;
    for user in [1u64, 2, 50, 78, 120] {
        for q in ["ZZYZX", "n°3", "MARIE", "absent", "", "N°36"] {
            let mut cursor: Option<String> = None;
            loop {
                let x = run(with, user, q, cursor.as_deref());
                let y = run(&without, user, q, cursor.as_deref());
                assert_eq!(x.rows, y.rows, "user {user} q={q} at {cursor:?}");
                assert_eq!(x.next_cursor, y.next_cursor, "user {user} q={q}");
                seen += x.rows.len();
                match x.next_cursor {
                    Some(c) => cursor = Some(c),
                    None => break,
                }
            }
        }
    }
    assert!(seen > 100, "rows seen {seen}");
}

/// Les sous-requêtes de la projection d'une vue.
fn nested(v: &View) -> Vec<&Query> {
    v.query
        .project
        .iter()
        .filter_map(|e| match e {
            CExpr::Array(q) | CExpr::Scalar(q) => Some(&**q),
            _ => None,
        })
        .collect()
}

/// #46 (retour d'Atlas v0.4) : `{count, rows}` filtré par `contains` prend
/// l'index de trigrammes, et rend ce que rendrait la lecture entière.
#[test]
fn a_count_and_its_page_in_one_answer_take_the_index() {
    let a = app("nested");
    fill(&a, 3000);
    let with = &a.p.views[a.p.view("kind_page").unwrap()];
    assert_eq!(nested(with).len(), 2);
    assert!(nested(with).iter().all(|q| q.steps[0].prefilter.is_some()));
    let mut without = with.clone();
    for e in &mut without.query.project {
        if let CExpr::Array(q) | CExpr::Scalar(q) = e {
            q.steps[0].prefilter = None;
        }
    }
    let kinds: Vec<u64> = {
        let counts = &a.p.views[a.p.view("kind_counts").unwrap()];
        // Une liste : présélectionner à chaque ligne coûterait plus.
        assert!(nested(counts).iter().all(|q| q.steps[0].prefilter.is_none()));
        a.page(counts, &[t("MARIE")], None).rows.iter().map(|r| id(r)).collect()
    };
    assert_eq!(kinds.len(), 6);
    let mut found = 0;
    for kind in &kinds {
        for q in QUERIES {
            for (size, page) in [
                (Value::Null, Value::Null),
                (Value::Int(3), Value::Int(2)),
                (Value::Int(100), Value::Int(4)),
            ] {
                let params = [Value::Id(*kind), t(q), size, page];
                let x = a.page(with, &params, None);
                let y = a.page(&without, &params, None);
                assert_eq!(x.rows, y.rows, "{params:?}");
                found += usize::from(x.rows[0][0] != Value::Int(0));
            }
        }
    }
    assert!(found > 200, "{found}");
    // Un texte absent ou rare ne lit plus le genre entier, deux fois.
    let reads = |v: &View, q: &str| {
        a.page(v, &[Value::Id(kinds[0]), t(q), Value::Null, Value::Null], None)
            .rows_read
    };
    assert!(reads(&without, "qqqq") > 800, "{}", reads(&without, "qqqq"));
    assert!(reads(with, "qqqq") < 40, "{}", reads(with, "qqqq"));
    assert!(reads(with, "zzyzx n°3") * 4 < reads(&without, "zzyzx n°3"));
    // Un texte fréquent : la lecture entière, à quelques clés d'index près.
    assert!(reads(with, "e") <= reads(&without, "e") + 64);
}

/// Deux colonnes jointes (`label || ' ' || note`, #47) : l'index sert le texte
/// calculé, à cheval sur les deux colonnes compris, sans copie dans la table ;
/// il suit l'écriture de l'une ou de l'autre, et sa reconstruction rend les
/// mêmes pages.
#[test]
fn joined_columns_are_searched_without_a_copy() {
    let source = format!(
        "{SOURCE}
view both(q text) as
  select v.id, v.label from visits v
  where contains_all(lower(v.label || ' ' || coalesce(v.note, '')), lower(:q))
  order by v.at, v.id page 6;
policy both: operator;
view across(q text) as
  select v.id from visits v
  where contains(unaccent(v.label || ' ' || v.note), unaccent(:q))
  order by v.id page 9;
policy across: operator;
action annotate(id id, note text = null) as begin
  update visits set note = :note where id = :id;
end;
policy annotate: operator;
"
    );
    let a = app_of("joined", program_of(&source));
    fill(&a, 2500);
    let visits = &a.p.schema.tables[a.p.schema.table("visits").unwrap()];
    assert_eq!(
        visits.searches.iter().filter(|d| d.cols == [5, 6]).count(),
        1,
        "one index for both views"
    );
    let words = [
        "zzyzx",
        "zzyzx rappel",
        "zzyzx absent",
        "petit n°3",
        "rappel 12",
        "aiguille",
        "",
        "é",
        "müller 7",
    ];
    for q in words.iter().chain(&QUERIES) {
        a.same("both", &[t(q)]);
        a.same("across", &[t(q)]);
    }
    // Un motif à cheval sur la fin du libellé et le début de la note.
    let (rows, _, _) = a.same("across", &[t("n°5 rappel 1")]);
    assert!(!rows.is_empty());
    // Un mot absent ne lit plus la table.
    let (rows, with, without) = a.same("both", &[t("qqqq")]);
    assert!(
        rows.is_empty() && without >= 2500 && with < 200,
        "{with} against {without}"
    );
    // L'index suit chacune des deux colonnes.
    let target = id(&a.same("both", &[t("zzyzx")]).0[0]);
    let finds = |q: &str| a.same("both", &[t(q)]).0.iter().any(|r| id(r) == target);
    a.act("annotate", &[Value::Id(target), t("Pamplemousse")]);
    assert!(finds("pamplemousse") && finds("ZZYZX pample"));
    a.act("relabel", &[Value::Id(target), t("Kumquat")]);
    assert!(finds("kumquat pamplemousse") && !finds("zzyzx"));
    a.act("annotate", &[Value::Id(target), Value::Null]);
    assert!(finds("kumquat") && !finds("pamplemousse"));
    // Une note nulle sans `coalesce` donne un texte nul : pas de réponse.
    assert!(a.same("across", &[t("kumquat")]).0.is_empty());
    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
    lingot_store::Reader::scan(
        &a.store.read().unwrap(),
        visits.tree,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            rows.push((u64::from_be_bytes(k.try_into().unwrap()), v.to_vec()));
            Ok(true)
        },
    )
    .unwrap();
    let pages = || {
        QUERIES
            .iter()
            .chain(&words)
            .map(|q| a.same("both", &[t(q)]).0)
            .collect::<Vec<_>>()
    };
    let before = pages();
    a.store
        .write(true, |w| lingot_store::search::rebuild(w, visits, &rows))
        .unwrap();
    assert!(before == pages(), "a rebuilt index renders other pages");
}
