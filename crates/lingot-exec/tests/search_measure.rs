//! Mesure de la recherche plein texte (8 décembre 2026), ignorée par
//! défaut :
//!
//! ```text
//! LINGOT_MEASURE_DIR=/chemin/de/travail LINGOT_MEASURE_ROWS=1000000 \
//!   cargo test --release -p lingot-exec --test search_measure -- --ignored --nocapture
//! ```
//!
//! Le texte est généré ici, jamais versionné : un vocabulaire de 50 000 mots
//! tirés selon une loi de Zipf, un titre de 3 à 8 mots, un corps de 20 à 60
//! mots. Relevés : débit d'écriture (insertion, puis modification du titre)
//! sans index, avec l'index global, avec l'index partitionné ; temps de construction de l'index sur la table
//! remplie ; latences p50 et p99 d'une recherche à un mot rare, à un mot
//! fréquent, à deux mots.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_view};
use lingot_store::{Store, WriteError, insert_row, update_row};
use std::time::Instant;

const TOML: &str = "name = \"m\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/m.redb\"\n";

const TABLE: &str = "
table docs (
  id id primary key,
  book_id int not null,
  title text not null,
  body text not null
);
page \"/login\" () render \"login.html\";
";

const GLOBAL: &str = "
view find_all(q text) as
  select d.id, d.title from docs d where matches(d.title, d.body, :q)
  order by rank desc, d.id desc limit 20;
policy find_all: public;
view recent_all(q text) as
  select d.id, d.title from docs d where matches(d.title, d.body, :q)
  order by d.id desc limit 20;
policy recent_all: public;
";

const PARTITIONED: &str = "
view find_book(book_id int, q text) as
  select d.id, d.title from docs d where d.book_id = :book_id and matches(d.title, d.body, :q)
  order by rank desc, d.id desc page 20;
policy find_book: public;
";

fn program(extra: &str) -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLE}{extra}"))],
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

const VOCAB: usize = 50_000;

/// Vocabulaire : des mots prononçables, quelques-uns accentués.
fn vocabulary() -> Vec<String> {
    let syl = [
        "ba", "be", "bi", "bo", "ca", "ce", "ci", "co", "da", "de", "di", "do", "fa", "fe", "fi", "ga", "go", "la",
        "le", "li", "lo", "ma", "me", "mi", "mo", "na", "ne", "ni", "no", "pa", "pe", "pi", "po", "ra", "re", "ri",
        "ro", "sa", "se", "si", "so", "ta", "te", "ti", "to", "va", "ve", "vi", "ré", "té", "ou", "an", "on", "in",
    ];
    let mut out = Vec::with_capacity(VOCAB);
    let mut seen = std::collections::HashSet::new();
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    while out.len() < VOCAB {
        let n = 1 + r.below(4) as usize + usize::from(out.len() > 200);
        let w: String = (0..n).map(|_| syl[r.below(syl.len() as u64) as usize]).collect();
        if seen.insert(w.clone()) {
            out.push(w);
        }
    }
    out
}

/// Tirage d'un rang selon Zipf (exposant 1) : table cumulée.
fn zipf_table() -> Vec<f64> {
    let mut acc = 0.0;
    (1..=VOCAB)
        .map(|r| {
            acc += 1.0 / r as f64;
            acc
        })
        .collect()
}

fn pick(r: &mut Rng, cdf: &[f64]) -> usize {
    let u = (r.next() >> 11) as f64 / (1u64 << 53) as f64 * cdf[cdf.len() - 1];
    cdf.partition_point(|&c| c < u).min(cdf.len() - 1)
}

fn text(r: &mut Rng, cdf: &[f64], vocab: &[String], min: u64, max: u64) -> String {
    let n = min + r.below(max - min + 1);
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push(if r.below(12) == 0 { ',' } else { ' ' });
            if s.ends_with(',') {
                s.push(' ');
            }
        }
        let w = &vocab[pick(r, cdf)];
        if i == 0 {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                s.extend(f.to_uppercase());
                s.push_str(c.as_str());
            }
        } else {
            s.push_str(w);
        }
    }
    s
}

fn row(r: &mut Rng, cdf: &[f64], vocab: &[String], books: u64) -> Vec<Value> {
    vec![
        Value::Null,
        Value::Int(r.below(books) as i64),
        Value::text(&text(r, cdf, vocab, 3, 8)),
        Value::text(&text(r, cdf, vocab, 20, 60)),
    ]
}

/// Écrit `n` lignes par transactions durables de 1 000, puis modifie le
/// titre de chacune (nouveaux mots), par transactions de 1 000 : lignes par
/// seconde à l'insertion, à la modification, et taille du fichier.
fn write_rate(p: &Program, path: &std::path::Path, n: u64, vocab: &[String], cdf: &[f64]) -> (f64, f64, u64) {
    let _ = std::fs::remove_file(path);
    let store = Store::open(path, &p.schema.trees, 256 << 20).unwrap();
    let ti = p.schema.table("docs").unwrap();
    let mut r = Rng(42);
    let mut rows: Vec<Vec<Value>> = (0..n).map(|_| row(&mut r, cdf, vocab, 1000)).collect();
    let began = Instant::now();
    for chunk in rows.chunks_mut(1000) {
        store
            .write(true, |w| {
                for vals in chunk.iter_mut() {
                    insert_row(w, &p.schema, ti, vals, false)?;
                }
                Ok::<_, WriteError>(())
            })
            .unwrap();
    }
    let rate = n as f64 / began.elapsed().as_secs_f64();
    let began = Instant::now();
    for chunk in rows.chunks(1000) {
        store
            .write(true, |w| {
                for old in chunk {
                    let Value::Id(id) = old[0] else { unreachable!() };
                    let mut new = old.clone();
                    new[2] = Value::text(&text(&mut r, cdf, vocab, 3, 8));
                    update_row(w, &p.schema, ti, id, old, &new)?;
                }
                Ok::<_, WriteError>(())
            })
            .unwrap();
    }
    let updates = n as f64 / began.elapsed().as_secs_f64();
    drop(store);
    (rate, updates, std::fs::metadata(path).unwrap().len())
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// Latences (ms) de `runs` recherches : p50, p99, moyenne des lignes lues
/// (des recherches qui aboutissent), échecs `too_costly`, essais.
fn latency(
    p: &Program,
    store: &Store,
    view: &str,
    runs: usize,
    mut args: impl FnMut(usize) -> Vec<Value>,
) -> (f64, f64, u64, usize, usize) {
    let v = &p.views[p.view(view).unwrap()];
    let mut times = Vec::with_capacity(runs);
    let mut read = 0;
    let mut costly = 0;
    for i in 0..runs {
        let a = args(i);
        let began = Instant::now();
        let r = store.read().unwrap();
        match run_view(&p.schema, &r, v, &a, None, None, 0) {
            Ok(res) => read += res.rows_read,
            Err(ExecError::Failed(c)) if c == "too_costly" => costly += 1,
            Err(e) => panic!("{e:?}"),
        }
        times.push(began.elapsed().as_secs_f64() * 1000.0);
    }
    let ok = (runs - costly).max(1) as u64;
    (pct(&mut times, 0.5), pct(&mut times, 0.99), read / ok, costly, runs)
}

#[test]
#[ignore]
fn measure() {
    let n: u64 = std::env::var("LINGOT_MEASURE_ROWS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_000_000);
    let dir = std::env::var("LINGOT_MEASURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join(format!("lingot-fts-measure-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    let vocab = vocabulary();
    let cdf = zipf_table();
    let plain = program("");
    let global = program(GLOBAL);
    let parted = program(PARTITIONED);

    // Débit d'écriture : 100 000 lignes, transactions durables de 1 000.
    let w = 100_000.min(n);
    for (name, p) in [
        ("no search index", &plain),
        ("global index", &global),
        ("partitioned index", &parted),
    ] {
        let (rate, updates, size) = write_rate(p, &dir.join("write.redb"), w, &vocab, &cdf);
        println!(
            "write {w} rows, {name}: insert {rate:.0} rows/s, update of the title {updates:.0} rows/s, file {} MB",
            size >> 20
        );
    }
    let _ = std::fs::remove_file(dir.join("write.redb"));

    // La table remplie, sans index de recherche.
    let path = dir.join("docs.redb");
    let _ = std::fs::remove_file(&path);
    let ti = plain.schema.table("docs").unwrap();
    {
        let store = Store::open(&path, &plain.schema.trees, 512 << 20).unwrap();
        let mut r = Rng(7);
        let began = Instant::now();
        let mut left = n;
        while left > 0 {
            let k = left.min(50_000);
            store
                .write(false, |w| {
                    for _ in 0..k {
                        let mut vals = row(&mut r, &cdf, &vocab, 1000);
                        insert_row(w, &plain.schema, ti, &mut vals, false)?;
                    }
                    Ok::<_, WriteError>(())
                })
                .unwrap();
            left -= k;
        }
        store.write(true, |_| Ok::<_, WriteError>(())).unwrap();
        println!(
            "filled {n} rows in {:.1} s, file {} MB",
            began.elapsed().as_secs_f64(),
            std::fs::metadata(&path).unwrap().len() >> 20
        );
    }

    // Mots : le plus fréquent, un rare, deux mots moyens.
    let frequent = |i: usize| vocab[i % 3].clone();
    let rare = |i: usize| vocab[20_000 + i * 37 % 9_000].clone();
    let two = |i: usize| format!("{} {}", vocab[200 + i * 7 % 300], vocab[500 + i * 13 % 300]);
    let runs = 200;

    for (name, p) in [("global", &global), ("partitioned", &parted)] {
        let store = Store::open(&path, &p.schema.trees, 512 << 20).unwrap();
        let t = &p.schema.tables[ti];
        let began = Instant::now();
        store
            .write(true, |w| {
                lingot_store::import::rebuild_table_indexes(w, t).map_err(|_| WriteError::TooCostly)
            })
            .unwrap();
        // Entrées (un mot dans une ligne) et clés (un mot dans un paquet de
        // 256 lignes : deux octets par entrée).
        let (entries, keys) = {
            let r = store.read().unwrap();
            let (mut e, mut k) = (0u64, 0u64);
            lingot_store::Reader::scan(
                &r,
                t.searches[0].tree,
                std::ops::Bound::Unbounded,
                std::ops::Bound::Unbounded,
                &mut |_, v| {
                    k += 1;
                    e += v.len() as u64 / 2;
                    Ok(true)
                },
            )
            .unwrap();
            (e, k)
        };
        println!(
            "{name} index of {n} rows built in {:.1} s: {entries} entries in {keys} keys, file {} MB",
            began.elapsed().as_secs_f64(),
            std::fs::metadata(&path).unwrap().len() >> 20
        );
        let report = |what: &str, (p50, p99, read, costly, runs): (f64, f64, u64, usize, usize)| {
            println!(
                "  {name} {what}: p50 {p50:.2} ms, p99 {p99:.2} ms, {read} rows read on average, {costly}/{runs} too_costly"
            );
        };
        if name == "global" {
            report(
                "rare word, by rank",
                latency(p, &store, "find_all", runs, |i| vec![Value::text(&rare(i))]),
            );
            report(
                "frequent word, by rank",
                latency(p, &store, "find_all", 20, |i| vec![Value::text(&frequent(i))]),
            );
            report(
                "frequent word, newest first",
                latency(p, &store, "recent_all", runs, |i| vec![Value::text(&frequent(i))]),
            );
            report(
                "two words, by rank",
                latency(p, &store, "find_all", runs, |i| vec![Value::text(&two(i))]),
            );
            report(
                "two words, newest first",
                latency(p, &store, "recent_all", runs, |i| vec![Value::text(&two(i))]),
            );
        } else {
            let book = |i: usize| Value::Int((i * 7919 % 1000) as i64);
            report(
                "rare word, by rank",
                latency(p, &store, "find_book", runs, |i| vec![book(i), Value::text(&rare(i))]),
            );
            report(
                "frequent word, by rank",
                latency(p, &store, "find_book", runs, |i| {
                    vec![book(i), Value::text(&frequent(i))]
                }),
            );
            report(
                "two words, by rank",
                latency(p, &store, "find_book", runs, |i| vec![book(i), Value::text(&two(i))]),
            );
        }
        // Retire l'index avant le suivant : la base garde ses lignes.
        store.write(true, |w| w.clear(t.searches[0].tree)).unwrap();
    }
    let _ = std::fs::remove_file(&path);
}
