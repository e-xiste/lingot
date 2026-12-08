//! Rapport 38 (8 décembre 2026) : pagination par distance d'une recherche
//! géographique aux bords des anneaux (distances égales, juste au bord du
//! premier anneau, du rayon), au pôle et à l'antiméridien, rayon de moins
//! d'un mètre. Chaque parcours de toutes les pages est comparé au calcul
//! direct sur tous les points (`distance_m`, puis tri par `(distance, id)`).

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_view;
use lingot_store::geo::distance_m;
use lingot_store::{Store, WriteError, insert_row};
use std::sync::Mutex;

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/g.redb\"\n";

const SOURCE: &str = "
table places (id id primary key, lat decimal(6), lon decimal(6));
page \"/login\" () render \"login.html\";
view near(lat decimal(6), lon decimal(6), km decimal(4)) as
  select p.id, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 3;
policy near: public;
view near_new(lat decimal(6), lon decimal(6), km decimal(4)) as
  select p.id from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by p.id desc page 3;
policy near_new: public;
";

static BUDGET: Mutex<()> = Mutex::new(());

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn pages_by_distance_match_the_direct_computation_at_ring_edges() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-rapport38-geo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let ti = p.schema.table("places").unwrap();
    let centres: [(i64, i64); 4] = [
        (0, 0),
        (90_000_000, 0),
        (10_000_000, 179_999_990),
        (-45_000_000, -180_000_000),
    ];
    // Points : copies du même point (distances égales), et une grille fine
    // autour de chaque centre (pas de 0,00001° ≈ 1,1 m) qui tombe sur les
    // bords des anneaux de 100, 200, 400 m.
    let mut pts: Vec<(i64, i64)> = Vec::new();
    let mut rng = Rng(7);
    for &(la, lo) in &centres {
        for _ in 0..5 {
            pts.push((la, lo));
        }
        for _ in 0..400 {
            let dla = (rng.next() % 801) as i64 - 400;
            let dlo = (rng.next() % 801) as i64 - 400;
            let lat = (la + dla * 10).clamp(-90_000_000, 90_000_000);
            let mut lon = lo + dlo * 10;
            if lon > 180_000_000 {
                lon -= 360_000_000;
            }
            if lon < -180_000_000 {
                lon += 360_000_000;
            }
            pts.push((lat, lon));
            // Une copie sur deux : égalités de distance.
            if rng.next().is_multiple_of(2) {
                pts.push((lat, lon));
            }
        }
    }
    let ids: Vec<u64> = store
        .write(true, |w| {
            let mut ids = Vec::new();
            for &(lat, lon) in &pts {
                let mut vals = vec![Value::Null, Value::Int(lat), Value::Int(lon)];
                ids.push(insert_row(w, &p.schema, ti, &mut vals, false)?.unwrap());
            }
            Ok::<_, WriteError>(ids)
        })
        .unwrap();
    let pages = |view: &str, params: &[Value]| -> Vec<(u64, i64)> {
        let v = &p.views[p.view(view).unwrap()];
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let r = store.read().unwrap();
            let page = run_view(&p.schema, &r, v, params, None, cursor.as_deref(), 0).unwrap();
            for row in &page.rows {
                let Value::Id(id) = row[0] else { panic!("{row:?}") };
                let d = match row.get(1) {
                    Some(Value::Int(m)) => *m,
                    _ => -1,
                };
                out.push((id, d));
            }
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => return out,
            }
        }
    };
    // Rayons en dixièmes de mètre (`decimal(4)` en km) : moins d'un mètre,
    // bords d'anneaux, plus que la grille.
    for &(la, lo) in &centres {
        for km4 in [1i64, 9, 1_000, 1_005, 2_000, 3_333, 4_000, 6_000, 10_000] {
            let r_m = (km4 / 10) as u64;
            let params = [Value::Int(la), Value::Int(lo), Value::Int(km4)];
            let mut want: Vec<(u64, u64)> = ids
                .iter()
                .zip(&pts)
                .map(|(&id, &(a, b))| {
                    (
                        distance_m(la as f64 / 1e6, lo as f64 / 1e6, a as f64 / 1e6, b as f64 / 1e6),
                        id,
                    )
                })
                .filter(|&(d, _)| d <= r_m)
                .collect();
            want.sort_unstable();
            let got = pages("near", &params);
            let got_keys: Vec<(u64, u64)> = got.iter().map(|&(id, d)| (d as u64, id)).collect();
            assert_eq!(got_keys, want, "centre ({la}, {lo}) radius {r_m} m");
            let mut recent: Vec<u64> = want.iter().map(|x| x.1).collect();
            recent.sort_unstable_by(|a, b| b.cmp(a));
            let got_recent: Vec<u64> = pages("near_new", &params).iter().map(|x| x.0).collect();
            assert_eq!(got_recent, recent, "newest first, centre ({la}, {lo}) radius {r_m} m");
        }
    }
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
