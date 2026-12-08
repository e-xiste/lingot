//! Mesure de la recherche géographique (8 décembre 2026), ignorée par
//! défaut :
//!
//! ```text
//! LINGOT_MEASURE_DIR=/chemin/de/travail LINGOT_MEASURE_ROWS=1000000 \
//!   cargo test --release -p lingot-exec --test geo_measure -- --ignored --nocapture
//! ```
//!
//! Les lieux sont générés ici, jamais versionnés, sur un rectangle de la
//! taille de l'Europe de l'Ouest (latitude 36 à 60, longitude −10 à 30) :
//! 70 % dans 60 villes (tailles selon une loi de Zipf, écart de 2 à 8 km
//! autour du centre), 30 % en campagne, uniformément. Relevés : débit
//! d'écriture avec et sans index (essais alternés : le disque ralentit en
//! chauffant), construction de l'index par `lingot migrate` sur la table
//! remplie, latences p50 et p99 d'un rayon de 1, 5 et 50 km en ville et en
//! campagne (première page par distance, cinquième page par curseur, et
//! par récence), d'un rectangle.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_view};
use lingot_store::migrate::{Mode, sync};
use lingot_store::{Store, WriteError, insert_row};
use std::time::Instant;

const TOML: &str = "name = \"m\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/m.redb\"\n";

const TABLE: &str = "
table places (
  id id primary key,
  name text not null,
  lat decimal(6) not null,
  lon decimal(6) not null
);
page \"/login\" () render \"login.html\";
";

const GEO: &str = "
view near(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, p.name, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 20;
policy near: public;
view near_new(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, p.name, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by p.id desc page 20;
policy near_new: public;
view area(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select p.id, p.name from places p
  where inside(p.lat, p.lon, :south, :west, :north, :east)
  order by p.id desc page 50;
policy area: public;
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
    /// Uniforme dans [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Approximativement normale (somme de quatre uniformes), écart 1.
    fn normal(&mut self) -> f64 {
        (self.unit() + self.unit() + self.unit() + self.unit() - 2.0) * 1.732
    }
}

const SOUTH: f64 = 36.0;
const NORTH: f64 = 60.0;
const WEST: f64 = -10.0;
const EAST: f64 = 30.0;
const CITIES: usize = 60;
/// Degrés de latitude par kilomètre.
const KM: f64 = 1.0 / 111.195;

/// Les villes : centre, écart (degrés de latitude), poids cumulé.
fn cities() -> Vec<(f64, f64, f64, f64)> {
    let mut r = Rng(0xC17E5);
    let mut acc = 0.0;
    (0..CITIES)
        .map(|i| {
            acc += 1.0 / (i + 1) as f64;
            let lat = SOUTH + 2.0 + r.unit() * (NORTH - SOUTH - 4.0);
            let lon = WEST + 2.0 + r.unit() * (EAST - WEST - 4.0);
            let sigma = (2.0 + 6.0 * r.unit()) * KM;
            (lat, lon, sigma, acc)
        })
        .collect()
}

fn place(r: &mut Rng, cities: &[(f64, f64, f64, f64)]) -> (f64, f64) {
    if r.unit() < 0.7 {
        let total = cities[cities.len() - 1].3;
        let u = r.unit() * total;
        let c = &cities[cities.partition_point(|x| x.3 < u).min(cities.len() - 1)];
        let lat = c.0 + r.normal() * c.2;
        let lon = c.1 + r.normal() * c.2 / (c.0.to_radians().cos());
        (lat, lon)
    } else {
        (SOUTH + r.unit() * (NORTH - SOUTH), WEST + r.unit() * (EAST - WEST))
    }
}

fn micro(x: f64) -> i64 {
    (x * 1e6).round() as i64
}

fn row(r: &mut Rng, cities: &[(f64, f64, f64, f64)]) -> Vec<Value> {
    let (lat, lon) = place(r, cities);
    vec![
        Value::Null,
        Value::text("un lieu"),
        Value::Int(micro(lat)),
        Value::Int(micro(lon)),
    ]
}

fn open(path: &std::path::Path, p: &Program, mode: Mode) -> Store {
    let store = Store::open(path, &p.schema.trees, 512 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, mode).unwrap();
    store
}

/// Écrit `n` lieux par transactions durables de 1 000 : lignes par seconde,
/// taille du fichier.
fn write_rate(p: &Program, path: &std::path::Path, n: u64, cities: &[(f64, f64, f64, f64)]) -> (f64, u64) {
    let _ = std::fs::remove_file(path);
    let store = open(path, p, Mode::Apply);
    let ti = p.schema.table("places").unwrap();
    let mut r = Rng(42);
    let mut rows: Vec<Vec<Value>> = (0..n).map(|_| row(&mut r, cities)).collect();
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
    drop(store);
    (rate, std::fs::metadata(path).unwrap().len())
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// Latences (ms) de `runs` recherches, à la page `page` (1 : la première,
/// sans curseur ; les pages d'avant sont lues sans être chronométrées) :
/// p50, p99, lignes rendues et lignes lues en moyenne (des recherches qui
/// aboutissent), échecs `too_costly`, recherches chronométrées (celles qui
/// ont assez de pages).
fn latency(
    p: &Program,
    store: &Store,
    view: &str,
    runs: usize,
    page: usize,
    mut args: impl FnMut(usize) -> Vec<Value>,
) -> (f64, f64, u64, u64, usize, usize) {
    let v = &p.views[p.view(view).unwrap()];
    let mut times = Vec::with_capacity(runs);
    let (mut rows, mut read, mut costly) = (0, 0, 0);
    for i in 0..runs {
        let a = args(i);
        let r = store.read().unwrap();
        let mut cursor: Option<String> = None;
        let mut skip = false;
        for _ in 1..page {
            match run_view(&p.schema, &r, v, &a, None, cursor.as_deref(), 0) {
                Ok(res) => match res.next_cursor {
                    Some(c) => cursor = Some(c),
                    None => {
                        skip = true;
                        break;
                    }
                },
                Err(_) => {
                    skip = true;
                    break;
                }
            }
        }
        if skip {
            continue;
        }
        let began = Instant::now();
        match run_view(&p.schema, &r, v, &a, None, cursor.as_deref(), 0) {
            Ok(res) => {
                rows += res.rows.len() as u64;
                read += res.rows_read;
            }
            Err(ExecError::Failed(c)) if c == "too_costly" => costly += 1,
            Err(e) => panic!("{e:?}"),
        }
        times.push(began.elapsed().as_secs_f64() * 1000.0);
    }
    if times.is_empty() {
        return (0.0, 0.0, 0, 0, 0, 0);
    }
    let n = times.len();
    let ok = (n - costly).max(1) as u64;
    (
        pct(&mut times, 0.5),
        pct(&mut times, 0.99),
        rows / ok,
        read / ok,
        costly,
        n,
    )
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
        .unwrap_or_else(|_| std::env::temp_dir().join(format!("lingot-geo-measure-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    let cities = cities();
    let plain = program("");
    let geo = program(GEO);

    // Débit d'écriture : 100 000 lieux, transactions durables de 1 000,
    // trois essais de chaque, alternés.
    let w = 100_000.min(n);
    for round in 1..=3 {
        for (name, p) in [("no index", &plain), ("geographic index", &geo)] {
            let (rate, size) = write_rate(p, &dir.join("write.redb"), w, &cities);
            println!(
                "write {w} places, {name}, run {round}: {rate:.0} rows/s, file {} MB",
                size >> 20
            );
        }
    }
    let _ = std::fs::remove_file(dir.join("write.redb"));

    // La table remplie sans index, puis `lingot migrate` avec la source qui
    // cherche.
    let path = dir.join("places.redb");
    let _ = std::fs::remove_file(&path);
    let ti = plain.schema.table("places").unwrap();
    {
        let store = open(&path, &plain, Mode::Apply);
        let mut r = Rng(7);
        let mut left = n;
        while left > 0 {
            let k = left.min(50_000);
            store
                .write(false, |w| {
                    for _ in 0..k {
                        let mut vals = row(&mut r, &cities);
                        insert_row(w, &plain.schema, ti, &mut vals, false)?;
                    }
                    Ok::<_, WriteError>(())
                })
                .unwrap();
            left -= k;
        }
        store.write(true, |_| Ok::<_, WriteError>(())).unwrap();
        println!(
            "filled {n} places, file {} MB",
            std::fs::metadata(&path).unwrap().len() >> 20
        );
    }
    let store = {
        let store = Store::open(&path, &geo.schema.trees, 512 << 20).unwrap();
        assert!(sync(&store, &geo.schema, &geo.migrations, Mode::Refuse).is_err());
        let began = Instant::now();
        sync(&store, &geo.schema, &geo.migrations, Mode::Apply).unwrap();
        println!(
            "migrate: geographic index of {n} places built in {:.1} s, file {} MB",
            began.elapsed().as_secs_f64(),
            std::fs::metadata(&path).unwrap().len() >> 20
        );
        store
    };

    let runs = 200;
    // En ville : près du centre d'une des 20 plus grandes villes ; en
    // campagne : n'importe où dans le rectangle (le plus souvent loin des
    // villes).
    let city = |i: usize| {
        let mut r = Rng(1000 + i as u64);
        let c = &cities[i % 20];
        (c.0 + r.normal() * c.2 * 0.5, c.1 + r.normal() * c.2 * 0.5)
    };
    let country = |i: usize| {
        let mut r = Rng(5000 + i as u64);
        (SOUTH + r.unit() * (NORTH - SOUTH), WEST + r.unit() * (EAST - WEST))
    };
    let circle =
        |(lat, lon): (f64, f64), km: i64| vec![Value::Int(micro(lat)), Value::Int(micro(lon)), Value::Int(km * 1000)];
    let report = |what: String, (p50, p99, rows, read, costly, n): (f64, f64, u64, u64, usize, usize)| {
        println!(
            "  {what}: p50 {p50:.2} ms, p99 {p99:.2} ms, {rows} rows returned, {read} rows read on average, {costly}/{n} too_costly"
        );
    };
    for km in [1, 5, 50] {
        for (place, at) in [
            ("city", &city as &dyn Fn(usize) -> (f64, f64)),
            ("countryside", &country),
        ] {
            report(
                format!("{km} km, {place}, nearest first, page 1"),
                latency(&geo, &store, "near", runs, 1, |i| circle(at(i), km)),
            );
            report(
                format!("{km} km, {place}, nearest first, page 5"),
                latency(&geo, &store, "near", runs, 5, |i| circle(at(i), km)),
            );
            report(
                format!("{km} km, {place}, newest first, page 1"),
                latency(&geo, &store, "near_new", runs, 1, |i| circle(at(i), km)),
            );
        }
    }
    let rect = |(lat, lon): (f64, f64), dlat: f64| {
        let dlon = dlat / lat.to_radians().cos();
        vec![
            Value::Int(micro(lat - dlat / 2.0)),
            Value::Int(micro(lon - dlon / 2.0)),
            Value::Int(micro(lat + dlat / 2.0)),
            Value::Int(micro(lon + dlon / 2.0)),
        ]
    };
    for (what, at, side) in [
        ("rectangle 2 km, city", &city as &dyn Fn(usize) -> (f64, f64), 2.0),
        ("rectangle 10 km, city", &city, 10.0),
        ("rectangle 50 km, city", &city, 50.0),
        ("rectangle 100 km, countryside", &country, 100.0),
    ] {
        report(
            what.to_string(),
            latency(&geo, &store, "area", runs, 1, |i| rect(at(i), side * KM)),
        );
    }
    drop(store);
    let _ = std::fs::remove_file(&path);
}
