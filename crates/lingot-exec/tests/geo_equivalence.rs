//! Recherche géographique : équivalence de l'index de cellules (8 décembre
//! 2026).
//!
//! Un jeu aléatoire (déterministe) de lieux : grappes urbaines, campagne,
//! points identiques, coordonnées nulles ou hors bornes, points sur les
//! bornes (pôles, antiméridien), de part et d'autre de l'antiméridien et
//! près des pôles. Des modifications, suppressions et écritures défaites.
//! Après chaque étape, chaque recherche (`within` par distance et par
//! récence, sur toute la table et par partition ; `inside`, rectangles qui
//! passent l'antiméridien compris) est comparée, page après page, à un
//! modèle naïf qui relit toutes les lignes et les filtre exactement : mêmes
//! lignes, même ordre, mêmes distances. Puis l'index reconstruit doit être
//! identique, octet pour octet, à celui que les écritures ont tenu ; et un
//! aller-retour export puis import rend le même index.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_view};
use lingot_store::geo;
use lingot_store::{Reader, Store, WriteError, delete_row, insert_row, update_row};
use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Recherches coupées par le budget : l'essai doit en voir.
static COSTLY: AtomicUsize = AtomicUsize::new(0);
/// Lignes rendues, et pages au-delà de la première : l'essai doit en voir
/// beaucoup.
static FOUND: AtomicUsize = AtomicUsize::new(0);
static PAGES: AtomicUsize = AtomicUsize::new(0);

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/g.redb\"\n";

const SOURCE: &str = "
table places (
  id id primary key,
  city int not null,
  lat decimal(6),
  lon decimal(5),
  name text not null
);
page \"/login\" () render \"login.html\";

view near(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 7;
policy near: public;
view near_new(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by p.id desc page 7;
policy near_new: public;
view near_city(city int, lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, distance from places p
  where p.city = :city and within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 5;
policy near_city: public;
view area(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select p.id, p.name from places p
  where inside(p.lat, p.lon, :south, :west, :north, :east)
  order by p.id desc page 9;
policy area: public;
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
    /// Entier dans `[-m, m]`.
    fn around(&mut self, m: i64) -> i64 {
        self.below(2 * m as u64 + 1) as i64 - m
    }
}

/// Centres des grappes, en degrés × 10^6 : villes, antiméridien, pôles.
const HUBS: &[(i64, i64)] = &[
    (48_856_600, 2_352_200),
    (45_764_000, 4_835_700),
    (-33_868_800, 151_209_300),
    (0, 179_990_000),
    (0, -179_990_000),
    (64_000_000, -179_950_000),
    (89_990_000, 0),
    (-89_995_000, 45_000_000),
    (10_000_000, 20_000_000),
];

const CITIES: u64 = 3;

/// Latitude (échelle 6) et longitude (échelle 5) d'un nouveau lieu.
fn point(r: &mut Rng) -> (Value, Value) {
    let clamp_lat = |v: i64| v.clamp(-90_000_000, 90_000_000);
    let wrap_lon = |v: i64| {
        if v > 180_000_000 {
            v - 360_000_000
        } else if v < -180_000_000 {
            v + 360_000_000
        } else {
            v
        }
    };
    let (lat, lon) = match r.below(20) {
        // Coordonnée absente ou hors bornes : jamais trouvée.
        0 => match r.below(4) {
            0 => return (Value::Null, Value::Int(r.around(18_000_000))),
            1 => return (Value::Int(r.around(90_000_000)), Value::Null),
            2 => return (Value::Int(90_000_001), Value::Int(0)),
            _ => return (Value::Int(0), Value::Int(18_000_001)),
        },
        // Sur les bornes.
        1 => (
            [90_000_000, -90_000_000, 0][r.below(3) as usize],
            [180_000_000, -180_000_000, 0][r.below(3) as usize],
        ),
        // Un même point, souvent.
        2 | 3 => (48_856_600, 2_352_200),
        // Campagne : n'importe où.
        4..=7 => (r.around(90_000_000), r.around(180_000_000)),
        // Grappe : un centre, un écart de 1 km à 100 km.
        _ => {
            let (la, lo) = HUBS[r.below(HUBS.len() as u64) as usize];
            let spread = [10_000, 100_000, 1_000_000][r.below(3) as usize];
            (clamp_lat(la + r.around(spread)), wrap_lon(lo + r.around(spread)))
        }
    };
    // La longitude est rangée à l'échelle 5.
    (Value::Int(lat), Value::Int(lon / 10))
}

fn fresh_row(r: &mut Rng) -> Vec<Value> {
    let (lat, lon) = point(r);
    vec![
        Value::Null,
        Value::Int(r.below(CITIES) as i64),
        lat,
        lon,
        Value::text("lieu"),
    ]
}

type Model = BTreeMap<u64, Vec<Value>>;

/// Un point du modèle, s'il est cherchable : `(lat × 10^6, lon × 10^5)`.
fn model_point(vals: &[Value]) -> Option<(i64, i64)> {
    let (Value::Int(lat), Value::Int(lon)) = (&vals[2], &vals[3]) else {
        return None;
    };
    (lat.abs() <= 90_000_000 && lon.abs() <= 18_000_000).then_some((*lat, *lon))
}

/// Une recherche : vue, paramètres.
#[derive(Clone, Debug)]
enum Q {
    Near {
        view: &'static str,
        city: Option<i64>,
        lat: i64,
        lon: i64,
        km: i64,
    },
    Area {
        s: i64,
        w: i64,
        n: i64,
        e: i64,
    },
}

/// Ce que le modèle naïf trouve : `(id, distance en mètres)`, dans l'ordre.
fn naive(model: &Model, q: &Q) -> Vec<(u64, i64)> {
    match *q {
        Q::Near {
            view,
            city,
            lat,
            lon,
            km,
        } => {
            let r_m = (km / 1000 * 1000 + km % 1000) as u64; // km à l'échelle 3 : des mètres
            let mut found: Vec<(u64, u64)> = Vec::new();
            for (&id, vals) in model {
                if let Some(c) = city
                    && vals[1] != Value::Int(c)
                {
                    continue;
                }
                let Some((la, lo)) = model_point(vals) else { continue };
                let d = geo::distance_m(
                    lat as f64 / 1e6,
                    lon as f64 / 1e6,
                    geo::degrees(la, 6),
                    geo::degrees(lo, 5),
                );
                if d <= r_m {
                    found.push((d, id));
                }
            }
            if view == "near_new" {
                found.sort_by_key(|a| std::cmp::Reverse(a.1));
            } else {
                found.sort();
            }
            found.into_iter().map(|(d, id)| (id, d as i64)).collect()
        }
        Q::Area { s, w, n, e } => {
            let mut found: Vec<(u64, i64)> = Vec::new();
            for (&id, vals) in model {
                let Some((la, lo)) = model_point(vals) else { continue };
                // Longitude du modèle à l'échelle 5, bornes à l'échelle 6.
                let lo6 = lo * 10;
                let lat_in = s <= la && la <= n;
                let lon_in = if w <= e {
                    w <= lo6 && lo6 <= e
                } else {
                    lo6 >= w || lo6 <= e
                };
                if lat_in && lon_in {
                    found.push((id, 0));
                }
            }
            found.sort_by_key(|a| std::cmp::Reverse(a.0));
            found
        }
    }
}

/// FNV-1a 64 bits.
struct Digest(u64);

impl Digest {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
}

/// Toutes les pages d'une recherche, comparées au modèle.
fn pages(p: &Program, store: &Store, model: &Model, q: &Q, d: &mut Digest) {
    let (view, params) = match *q {
        Q::Near {
            view,
            city,
            lat,
            lon,
            km,
        } => {
            let mut v: Vec<Value> = city.map(Value::Int).into_iter().collect();
            v.extend([Value::Int(lat), Value::Int(lon), Value::Int(km)]);
            (view, v)
        }
        Q::Area { s, w, n, e } => ("area", vec![Value::Int(s), Value::Int(w), Value::Int(n), Value::Int(e)]),
    };
    let v = &p.views[p.view(view).unwrap()];
    let mut got: Vec<(u64, i64)> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let r = store.read().unwrap();
        let res = match run_view(&p.schema, &r, v, &params, None, cursor.as_deref(), 0) {
            Ok(res) => res,
            Err(ExecError::Failed(c)) if c == "too_costly" => {
                d.bytes(b"too_costly");
                COSTLY.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(e) => panic!("{q:?}: {e:?}"),
        };
        for row in &res.rows {
            let Value::Id(id) = row[0] else { panic!("{row:?}") };
            let dist = match &row[1] {
                Value::Int(m) => *m,
                _ => 0,
            };
            got.push((id, dist));
        }
        match res.next_cursor {
            Some(c) => {
                d.bytes(c.as_bytes());
                cursor = Some(c);
                PAGES.fetch_add(1, Ordering::Relaxed);
            }
            None => break,
        }
    }
    FOUND.fetch_add(got.len(), Ordering::Relaxed);
    assert_eq!(got, naive(model, q), "{q:?}");
}

/// Recherches : autour des grappes, au hasard, sur les bornes ; rayons de
/// 1 m à 1 000 km ; rectangles ordinaires, plats, d'un point, qui passent
/// l'antiméridien, de tout le globe.
fn queries(r: &mut Rng) -> Vec<Q> {
    let mut out = Vec::new();
    let radii = [1, 100, 1_000, 5_000, 50_000, 300_000, 1_000_000];
    let mut centres: Vec<(i64, i64)> = HUBS.to_vec();
    centres.extend([
        (90_000_000, 0),
        (-90_000_000, 180_000_000),
        (0, 180_000_000),
        (0, -180_000_000),
    ]);
    for _ in 0..6 {
        centres.push((r.around(90_000_000), r.around(180_000_000)));
    }
    for (i, &(lat, lon)) in centres.iter().enumerate() {
        let km = radii[(i + r.below(radii.len() as u64) as usize) % radii.len()];
        for view in ["near", "near_new"] {
            out.push(Q::Near {
                view,
                city: None,
                lat,
                lon,
                km,
            });
        }
        out.push(Q::Near {
            view: "near_city",
            city: Some(r.below(CITIES) as i64),
            lat,
            lon,
            km: radii[r.below(radii.len() as u64) as usize],
        });
    }
    // Tous les rayons autour de Paris (points identiques compris).
    for km in radii {
        out.push(Q::Near {
            view: "near",
            city: None,
            lat: 48_856_600,
            lon: 2_352_200,
            km,
        });
    }
    let rects = [
        (48_000_000, 2_000_000, 49_000_000, 3_000_000),
        (-10_000_000, 179_000_000, 10_000_000, -179_000_000),
        (60_000_000, 170_000_000, 70_000_000, -170_000_000),
        (89_000_000, -180_000_000, 90_000_000, 180_000_000),
        (-90_000_000, -180_000_000, 90_000_000, 180_000_000),
        (48_856_600, 2_352_200, 48_856_600, 2_352_200),
        (0, 180_000_000, 0, -180_000_000),
        (-90_000_000, 0, -89_000_000, 90_000_000),
    ];
    for (s, w, n, e) in rects {
        out.push(Q::Area { s, w, n, e });
    }
    for _ in 0..6 {
        let a = r.around(90_000_000);
        let b = r.around(90_000_000);
        out.push(Q::Area {
            s: a.min(b),
            w: r.around(180_000_000),
            n: a.max(b),
            e: r.around(180_000_000),
        });
    }
    out
}

fn all_searches(p: &Program, store: &Store, model: &Model, qs: &[Q], d: &mut Digest) {
    for q in qs {
        pages(p, store, model, q, d);
    }
}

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

#[test]
fn every_geographic_search_matches_the_naive_model() {
    let p = program();
    let dir = std::env::temp_dir().join(format!("lingot-exec-geo-eq-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = open(&dir.join("db.redb"), &p);
    let ti = p.schema.table("places").unwrap();
    let t = &p.schema.tables[ti];
    let trees: Vec<usize> = t.searches.iter().map(|x| x.tree).collect();
    assert_eq!(trees.len(), 2, "one global index, one by city");
    assert!(t.searches.iter().all(|x| x.geo));
    let index = |store: &Store| -> Vec<_> { trees.iter().map(|&x| raw_index(store, x)).collect() };
    let mut r = Rng(0x6E0_5EED);
    let mut model: Model = BTreeMap::new();
    let mut d = Digest(0xCBF2_9CE4_8422_2325);
    let qs = queries(&mut r);

    // 1. Des lieux, par transactions de tailles diverses.
    let mut left = 3000u64;
    while left > 0 {
        let k = left.min(1 + r.below(400));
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
    let (found, pages) = (FOUND.load(Ordering::Relaxed), PAGES.load(Ordering::Relaxed));
    assert!(found > 5_000 && pages > 500, "{found} rows, {pages} pages");
    // Sous un petit budget : coupé, jamais faux.
    lingot_exec::set_row_budget(1_000);
    all_searches(&p, &store, &model, &qs, &mut d);
    lingot_exec::set_row_budget(lingot_exec::ROW_BUDGET_DEFAULT);
    assert!(COSTLY.load(Ordering::Relaxed) > 0);

    // 2. Déplacements, changements de partition, autre colonne, coordonnée
    //    retirée, suppressions.
    for _round in 0..4 {
        let ids: Vec<u64> = model.keys().copied().collect();
        let mut next = model.clone();
        store
            .write(true, |w| {
                for _ in 0..300 {
                    let id = ids[r.below(ids.len() as u64) as usize];
                    let Some(old) = next.get(&id).cloned() else { continue };
                    let mut new = old.clone();
                    match r.below(5) {
                        0 => {
                            let (lat, lon) = point(&mut r);
                            new[2] = lat;
                            new[3] = lon;
                        }
                        1 => new[1] = Value::Int(r.below(CITIES) as i64),
                        2 => new[4] = Value::text("autre nom"),
                        3 => new[3] = Value::Null,
                        _ => {
                            delete_row(w, &p.schema, ti, id)?;
                            next.remove(&id);
                            continue;
                        }
                    }
                    update_row(w, &p.schema, ti, id, &old, &new)?;
                    next.insert(id, new);
                }
                Ok::<_, WriteError>(())
            })
            .unwrap();
        model = next;
        all_searches(&p, &store, &model, &qs, &mut d);
    }

    // 3. Une transaction défaite ne laisse rien dans l'index.
    let before = index(&store);
    let failed: Result<(), WriteError> = store.write(true, |w| {
        for _ in 0..50 {
            let mut vals = fresh_row(&mut r);
            insert_row(w, &p.schema, ti, &mut vals, false)?;
        }
        Err(WriteError::TooCostly)
    });
    assert!(failed.is_err());
    assert_eq!(index(&store), before);

    // 4. L'index reconstruit est celui que les écritures ont tenu.
    store
        .write(true, |w| lingot_store::search::rebuild(w, t, &rows(&store, t.tree)))
        .unwrap();
    assert_eq!(index(&store), before);

    // 5. Export puis import dans une base neuve : même index, mêmes
    //    réponses.
    store.close().unwrap();
    drop(store);
    let out = dir.join("export");
    lingot_store::export::export_closed(&dir.join("db.redb"), &p.schema, &out).unwrap();
    let store = open(&dir.join("db2.redb"), &p);
    lingot_store::import::import_dir(&store, &p.schema, &out, &|pw: &[String]| pw.to_vec()).unwrap();
    assert_eq!(index(&store), before);
    all_searches(&p, &store, &model, &qs, &mut d);

    // 6. Tout supprimé : index vide.
    store
        .write(true, |w| {
            for &id in model.keys() {
                delete_row(w, &p.schema, ti, id)?;
            }
            Ok::<_, WriteError>(())
        })
        .unwrap();
    assert!(index(&store).iter().all(Vec::is_empty));
    let _ = std::fs::remove_dir_all(&dir);
}

fn open(path: &std::path::Path, p: &Program) -> Store {
    let store = Store::open(path, &p.schema.trees, 16 << 20).unwrap();
    lingot_store::migrate::sync(&store, &p.schema, &p.migrations, lingot_store::migrate::Mode::Refuse).unwrap();
    store
}

fn rows(store: &Store, tree: usize) -> Vec<(u64, Vec<u8>)> {
    let r = store.read().unwrap();
    let mut out = Vec::new();
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        out.push((u64::from_be_bytes(k.try_into().unwrap()), v.to_vec()));
        Ok(true)
    })
    .unwrap();
    out
}
