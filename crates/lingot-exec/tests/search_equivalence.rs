//! Recherche plein texte : équivalence de l'index (8 décembre 2026).
//!
//! Un jeu aléatoire (déterministe) de lignes, de modifications, de
//! suppressions, d'écritures défaites et d'identifiants donnés, avec des mots
//! répétés, des accents (composés et écrits à part), des colonnes vides ou
//! nulles. Après chaque étape, chaque recherche est comparée :
//!
//! - à un modèle naïf, qui relit toutes les lignes : mêmes lignes, même
//!   ordre ;
//! - à l'empreinte des réponses du format d'index d'avant le 8 décembre 2026
//!   (une entrée par mot et par ligne) : mêmes pages, mêmes curseurs, mêmes
//!   lignes lues (`rows_read`), donc mêmes budgets.
//!
//! Puis l'index reconstruit doit être identique, octet pour octet, à celui
//! que les écritures ont tenu. Enfin, une modification qui ne change aucun
//! mot n'écrit pas dans l'index.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_view};
use lingot_store::search as fts;
use lingot_store::{Reader, Store, WriteError, delete_row, insert_row, update_row};
use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Recherches coupées par le budget : l'essai doit en voir.
static COSTLY: AtomicUsize = AtomicUsize::new(0);

const TOML: &str = "name = \"eq\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/e.redb\"\n";

const SOURCE: &str = "
table docs (
  id id primary key,
  book_id int not null,
  n int not null default 0,
  title text not null,
  body text
);
page \"/login\" () render \"login.html\";

view find(book_id int, q text) as
  select d.id from docs d where d.book_id = :book_id and matches(d.title, d.body, :q)
  order by rank desc, d.id desc page 7;
policy find: public;
view newest(book_id int, q text) as
  select d.id from docs d where d.book_id = :book_id and matches(d.title, d.body, :q)
  order by d.id desc page 7;
policy newest: public;
view find_all(q text) as
  select d.id from docs d where matches(d.title, d.body, :q)
  order by rank desc, d.id desc page 11;
policy find_all: public;
view recent_all(q text) as
  select d.id from docs d where matches(d.title, d.body, :q)
  order by d.id desc page 11;
policy recent_all: public;
";

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

/// Générateur pseudo-aléatoire (xorshift64*), déterministe.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Vocabulaire : mots fréquents et rares, accents composés ou écrits à
/// part, casse, mots qui en commencent d'autres, mots trop courts ou trop
/// longs (ignorés).
const WORDS: &[&str] = &[
    "chat",
    "chaton",
    "chats",
    "chien",
    "Été",
    "ete",
    "e\u{301}te\u{301}",
    "ÉCOLE",
    "école",
    "jardin",
    "jardinier",
    "pomme",
    "poire",
    "prune",
    "Straße",
    "strasse",
    "œuvre",
    "noir",
    "noire",
    "x",
    "a1",
    "2026",
    "rendez-vous",
    "l'été",
    "ΑΛΦΑ",
    "άλφα",
    "rare",
    "zèbre",
    "zebu",
    "chaise",
    "cha",
    "pré",
    "prés",
    "près",
    "prêt",
];

fn word(r: &mut Rng) -> String {
    // Une loi grossièrement décroissante : les premiers mots plus souvent.
    let i = (r.below(WORDS.len() as u64) * r.below(WORDS.len() as u64)) / WORDS.len() as u64;
    if r.below(97) == 0 {
        return "y".repeat(41);
    }
    // Soixante mots en `num…` : un début de mot qui en couvre plus de 32.
    if r.below(8) == 0 {
        return format!("num{}", r.below(60));
    }
    WORDS[i as usize].to_string()
}

fn text(r: &mut Rng, max: u64) -> String {
    let n = r.below(max + 1);
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push_str([" ", ", ", "  ", "-", " ; "][r.below(5) as usize]);
        }
        s.push_str(&word(r));
    }
    s
}

fn body(r: &mut Rng) -> Value {
    match r.below(6) {
        0 => Value::Null,
        1 => Value::text(""),
        _ => Value::text(&text(r, 12)),
    }
}

const BOOKS: u64 = 3;

fn fresh_row(r: &mut Rng) -> Vec<Value> {
    vec![
        Value::Null,
        Value::Int(r.below(BOOKS) as i64),
        Value::Int(0),
        Value::text(&text(r, 5)),
        body(r),
    ]
}

/// Lignes présentes, d'après le modèle : `id` → valeurs.
type Model = BTreeMap<u64, Vec<Value>>;

/// FNV-1a 64 bits.
struct Digest(u64);

impl Digest {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Ce que le modèle naïf trouve : les `id`, dans l'ordre de la vue.
fn naive(p: &Program, model: &Model, book: Option<i64>, q: &str, ranked: bool) -> Vec<u64> {
    let t = &p.schema.tables[p.schema.table("docs").unwrap()];
    let def = &t.searches[0];
    let Ok(Some(parsed)) = fts::parse_query(q) else {
        return Vec::new();
    };
    let mut found: Vec<(u32, u64)> = Vec::new();
    for (&id, vals) in model {
        if let Some(b) = book
            && vals[1] != Value::Int(b)
        {
            continue;
        }
        let terms = fts::row_terms(def, vals);
        if !parsed.full.iter().all(|w| terms.contains_key(w)) {
            continue;
        }
        let pre: u32 = terms
            .iter()
            .filter(|(k, _)| k.starts_with(&parsed.prefix))
            .map(|(_, &w)| u32::from(w))
            .sum();
        if pre == 0 {
            continue;
        }
        let rank = parsed.full.iter().map(|w| u32::from(terms[w])).sum::<u32>() + pre;
        found.push((rank, id));
    }
    if ranked {
        found.sort_by(|a, b| b.cmp(a));
    } else {
        found.sort_by_key(|a| std::cmp::Reverse(a.1));
    }
    found.into_iter().map(|(_, id)| id).collect()
}

/// Toutes les pages d'une recherche : comparées au modèle, versées dans
/// l'empreinte (lignes, curseurs, lignes lues).
fn pages(p: &Program, store: &Store, model: &Model, view: &str, book: Option<i64>, q: &str, d: &mut Digest) {
    let v = &p.views[p.view(view).unwrap()];
    let ranked = view == "find" || view == "find_all";
    let mut params = Vec::new();
    if let Some(b) = book {
        params.push(Value::Int(b));
    }
    params.push(Value::text(q));
    let mut got = Vec::new();
    let mut cursor: Option<String> = None;
    d.bytes(view.as_bytes());
    d.bytes(q.as_bytes());
    loop {
        let r = store.read().unwrap();
        let res = match run_view(&p.schema, &r, v, &params, None, cursor.as_deref(), 0) {
            Ok(res) => res,
            Err(ExecError::Failed(c)) if c == "too_costly" => {
                d.bytes(b"too_costly");
                COSTLY.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(e) => panic!("{view} {q:?}: {e:?}"),
        };
        d.u64(res.rows_read);
        d.u64(res.rows.len() as u64);
        for row in &res.rows {
            let Value::Id(id) = row[0] else { panic!("{row:?}") };
            d.u64(id);
            got.push(id);
        }
        match res.next_cursor {
            Some(c) => {
                d.bytes(c.as_bytes());
                cursor = Some(c);
            }
            None => break,
        }
    }
    assert_eq!(got, naive(p, model, book, q, ranked), "{view} {book:?} {q:?}");
}

/// Requêtes : mots seuls, débuts de mot, plusieurs mots, mots absents.
fn queries(r: &mut Rng) -> Vec<String> {
    let mut out: Vec<String> = [
        "chat",
        "cha",
        "c",
        "ch",
        "ete",
        "Été",
        "pr",
        "pre",
        "école",
        "strasse",
        "alpha",
        "αλφα",
        "jardin jard",
        "chat chien",
        "chat noir cha",
        "pomme poire prune",
        "rare",
        "zz",
        "",
        " , ",
        "2026",
        "rendez vous",
        "chats chat",
        "chat chat",
        "p",
        "num",
        "nu",
        "chat num",
        "num1 num",
        "num12 chat nu",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for _ in 0..25 {
        let n = 1 + r.below(3);
        let mut q: Vec<String> = (0..n).map(|_| word(r)).collect();
        if r.below(2) == 0
            && let Some(last) = q.last_mut()
        {
            let keep = 1 + r.below(last.chars().count() as u64) as usize;
            *last = last.chars().take(keep).collect();
        }
        out.push(q.join(" "));
    }
    out
}

fn all_searches(p: &Program, store: &Store, model: &Model, qs: &[String], d: &mut Digest) {
    for q in qs {
        for b in 0..BOOKS as i64 {
            pages(p, store, model, "find", Some(b), q, d);
            pages(p, store, model, "newest", Some(b), q, d);
        }
        pages(p, store, model, "find_all", None, q, d);
        pages(p, store, model, "recent_all", None, q, d);
    }
}

/// Contenu brut de l'index de recherche.
fn raw_index(store: &Store, tree: usize) -> Vec<(Vec<u8>, Vec<u8>)> {
    let r = store.read().unwrap();
    let mut out = Vec::new();
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        out.push((k.to_vec(), v.to_vec()));
        Ok(true)
    })
    .unwrap();
    out
}

/// Empreinte des réponses relevée sur le format d'index d'avant (une entrée
/// par mot et par ligne, binaire 3562237) : le nouveau format rend les mêmes
/// pages, les mêmes curseurs et les mêmes lignes lues.
const EXPECTED_DIGEST: u64 = 0x1d95_bdc5_549c_7403;

#[test]
fn every_search_matches_the_naive_model_and_the_former_index() {
    let p = program();
    let dir = std::env::temp_dir().join(format!("lingot-exec-fts-eq-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    let ti = p.schema.table("docs").unwrap();
    let t = &p.schema.tables[ti];
    let trees: Vec<usize> = t.searches.iter().map(|x| x.tree).collect();
    assert_eq!(trees.len(), 2, "one partitioned index, one global");
    let index = |store: &Store| -> Vec<_> { trees.iter().map(|&x| raw_index(store, x)).collect() };
    let mut r = Rng(0x5EED_F00D);
    let mut model: Model = BTreeMap::new();
    let mut d = Digest(0xCBF2_9CE4_8422_2325);
    let qs = queries(&mut r);

    // 1. Des lignes, par transactions de tailles diverses : plus de 1 000
    //    lignes, pour franchir plusieurs paquets d'identifiants.
    let mut left = 1300u64;
    while left > 0 {
        let k = left.min(1 + r.below(200));
        let mut added = Vec::new();
        store
            .write(true, |w| {
                for _ in 0..k {
                    let mut vals = fresh_row(&mut r);
                    let id = insert_row(w, &p.schema, ti, &mut vals, false)?.unwrap();
                    added.push((id, vals));
                }
                Ok::<_, WriteError>(())
            })
            .unwrap();
        model.extend(added);
        left -= k;
    }
    all_searches(&p, &store, &model, &qs, &mut d);
    // Sous un petit budget : les mêmes recherches coupent au même endroit.
    lingot_exec::set_row_budget(300);
    all_searches(&p, &store, &model, &qs, &mut d);
    lingot_exec::set_row_budget(lingot_exec::ROW_BUDGET_DEFAULT);
    assert!(COSTLY.load(Ordering::Relaxed) > 0);

    // 2. Modifications (texte, mêmes mots autrement écrits, partition, autre
    //    colonne), suppressions, identifiants donnés anciens et lointains.
    for round in 0..6u64 {
        let ids: Vec<u64> = model.keys().copied().collect();
        let mut next = model.clone();
        store
            .write(true, |w| {
                for _ in 0..120 {
                    let id = ids[r.below(ids.len() as u64) as usize];
                    let Some(old) = next.get(&id).cloned() else { continue };
                    let mut new = old.clone();
                    match r.below(6) {
                        0 => new[3] = Value::text(&text(&mut r, 5)),
                        1 => new[4] = body(&mut r),
                        2 => new[1] = Value::Int(r.below(BOOKS) as i64),
                        3 => new[2] = Value::Int(r.below(100) as i64),
                        4 => {
                            if let Value::Text(s) = &old[3] {
                                new[3] = Value::text(&format!("  {}!", s.to_uppercase()));
                            }
                        }
                        _ => {
                            delete_row(w, &p.schema, ti, id)?;
                            next.remove(&id);
                            continue;
                        }
                    }
                    update_row(w, &p.schema, ti, id, &old, &new)?;
                    next.insert(id, new);
                }
                // Identifiants donnés : un trou rempli, un très ancien, un
                // très lointain (le compteur suit).
                for given in [3 + round * 2, 900 + round * 37, 5_000 + round * 1_000] {
                    if next.contains_key(&given) {
                        continue;
                    }
                    let mut vals = fresh_row(&mut r);
                    vals[0] = Value::Id(given);
                    if let Some(id) = insert_row(w, &p.schema, ti, &mut vals, true)? {
                        next.insert(id, vals);
                    }
                }
                Ok::<_, WriteError>(())
            })
            .unwrap();
        model = next;
        all_searches(&p, &store, &model, &qs[..20], &mut d);
    }

    // 3. Écritures défaites : une transaction entière, puis une partie d'une
    //    transaction (`rollback_to`), comme une action qui échoue.
    let before = index(&store);
    let ids: Vec<u64> = model.keys().copied().collect();
    let failed: Result<(), WriteError> = store.write(true, |w| {
        for &id in ids.iter().step_by(5) {
            delete_row(w, &p.schema, ti, id)?;
        }
        for _ in 0..50 {
            let mut vals = fresh_row(&mut r);
            insert_row(w, &p.schema, ti, &mut vals, false)?;
        }
        Err(WriteError::TooCostly)
    });
    assert!(failed.is_err());
    assert_eq!(index(&store), before);
    let mut kept = Vec::new();
    store
        .write(true, |w| {
            let mark = w.mark();
            for &id in ids.iter().step_by(3) {
                let old = model[&id].clone();
                let mut new = old.clone();
                new[3] = Value::text("défait chat");
                update_row(w, &p.schema, ti, id, &old, &new)?;
            }
            for &id in ids.iter().skip(1).step_by(4) {
                delete_row(w, &p.schema, ti, id)?;
            }
            w.rollback_to(mark).map_err(WriteError::from)?;
            for _ in 0..30 {
                let mut vals = fresh_row(&mut r);
                let id = insert_row(w, &p.schema, ti, &mut vals, false)?.unwrap();
                kept.push((id, vals));
            }
            Ok::<_, WriteError>(())
        })
        .unwrap();
    model.extend(kept);
    all_searches(&p, &store, &model, &qs, &mut d);

    // 4. L'index reconstruit est celui que les écritures ont tenu.
    let held = index(&store);
    store
        .write(true, |w| {
            lingot_store::import::rebuild_table_indexes(w, t).map_err(|_| WriteError::TooCostly)
        })
        .unwrap();
    assert_eq!(index(&store), held);
    all_searches(&p, &store, &model, &qs[..10], &mut d);

    // 5. Tout supprimé : l'index est vide.
    let ids: Vec<u64> = model.keys().copied().collect();
    store
        .write(true, |w| {
            for id in ids {
                delete_row(w, &p.schema, ti, id)?;
            }
            Ok::<_, WriteError>(())
        })
        .unwrap();
    model.clear();
    assert!(index(&store).iter().all(|x| x.is_empty()));
    all_searches(&p, &store, &model, &qs[..5], &mut d);

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
    println!("digest {:#018x}", d.0);
    assert_eq!(d.0, EXPECTED_DIGEST, "digest {:#018x}", d.0);
}

#[test]
fn an_update_that_changes_no_word_does_not_touch_the_index() {
    let p = program();
    let dir = std::env::temp_dir().join(format!("lingot-exec-fts-same-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    let ti = p.schema.table("docs").unwrap();
    let t = &p.schema.tables[ti];
    let trees: Vec<usize> = t.searches.iter().map(|x| x.tree).collect();
    assert_eq!(trees.len(), 2, "one partitioned index, one global");
    let mut vals = vec![
        Value::Null,
        Value::Int(1),
        Value::Int(0),
        Value::text("Le chat noir"),
        Value::text("Été, jardin"),
    ];
    let id = store
        .write(true, |w| insert_row(w, &p.schema, ti, &mut vals, false))
        .unwrap()
        .unwrap();
    let before: Vec<_> = trees.iter().map(|&x| raw_index(&store, x)).collect();
    let written = |change: &dyn Fn(&mut Vec<Value>)| -> Vec<usize> {
        let old = vals.clone();
        let mut new = vals.clone();
        change(&mut new);
        store
            .write(true, |w| {
                w.take_written();
                update_row(w, &p.schema, ti, id, &old, &new)?;
                // Remis comme avant, pour l'essai suivant.
                let written = w.take_written();
                update_row(w, &p.schema, ti, id, &new, &old)?;
                Ok::<_, WriteError>(written)
            })
            .unwrap()
    };
    // Une autre colonne.
    let w = written(&|v| v[2] = Value::Int(7));
    assert!(w.contains(&t.tree));
    assert!(trees.iter().all(|x| !w.contains(x)), "{w:?}");
    // Les mêmes mots, autrement écrits : casse, accents, ponctuation.
    let w = written(&|v| v[3] = Value::text("LE CHAT, noir !"));
    assert!(w.contains(&t.tree));
    assert!(trees.iter().all(|x| !w.contains(x)), "{w:?}");
    let w = written(&|v| v[4] = Value::text("ete — JARDIN"));
    assert!(trees.iter().all(|x| !w.contains(x)), "{w:?}");
    // Un mot de plus : l'index est écrit.
    let w = written(&|v| v[3] = Value::text("Le chat noir chat"));
    assert!(trees.iter().all(|x| w.contains(x)), "{w:?}");
    let after: Vec<_> = trees.iter().map(|&x| raw_index(&store, x)).collect();
    assert_eq!(after, before);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
