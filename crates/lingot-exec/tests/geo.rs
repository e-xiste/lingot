//! Recherche géographique (8 décembre 2026), sans serveur : cas limites
//! (antiméridien, pôles, points identiques, rayon nul ou énorme, arguments
//! nuls), curseurs, et coût borné (lecture par anneaux, budget).

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, ViewResult, run_view};
use lingot_store::{Store, WriteError, insert_row};
use std::sync::Mutex;

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/g.redb\"\n";

const SOURCE: &str = "
table places (
  id id primary key,
  lat decimal(6),
  lon decimal(6)
);
page \"/login\" () render \"login.html\";

view near(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id page 2;
policy near: public;
view near_new(lat decimal(6), lon decimal(6), km decimal(3)) as
  select p.id, distance from places p
  where within(p.lat, p.lon, :lat, :lon, :km)
  order by p.id desc page 2;
policy near_new: public;
view area(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select p.id from places p
  where inside(p.lat, p.lon, :south, :west, :north, :east)
  order by p.id desc page 20;
policy area: public;
";

/// Le budget de lecture est global au processus.
static BUDGET: Mutex<()> = Mutex::new(());

struct App {
    p: Program,
    store: Store,
    dir: std::path::PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-exec-geo-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store, dir }
}

/// Degrés × 10^6.
fn deg(x: f64) -> i64 {
    (x * 1e6).round() as i64
}

impl App {
    fn add(&self, points: &[(f64, f64)]) -> Vec<u64> {
        let ti = self.p.schema.table("places").unwrap();
        self.store
            .write(true, |w| {
                let mut ids = Vec::new();
                for &(lat, lon) in points {
                    let mut vals = vec![Value::Null, Value::Int(deg(lat)), Value::Int(deg(lon))];
                    ids.push(insert_row(w, &self.p.schema, ti, &mut vals, false)?.unwrap());
                }
                Ok::<_, WriteError>(ids)
            })
            .unwrap()
    }
    fn view(&self, view: &str, params: &[Value], cursor: Option<&str>) -> Result<ViewResult, ExecError> {
        let v = &self.p.views[self.p.view(view).unwrap()];
        let r = self.store.read().unwrap();
        run_view(&self.p.schema, &r, v, params, None, cursor, 0)
    }
    /// Toutes les pages : `(id, distance en mètres)`, et les lignes lues par
    /// la première page.
    fn all(&self, view: &str, params: &[Value]) -> (Vec<(u64, i64)>, u64) {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        let mut first = None;
        loop {
            let page = self.view(view, params, cursor.as_deref()).unwrap();
            first.get_or_insert(page.rows_read);
            for r in &page.rows {
                let Value::Id(id) = r[0] else { panic!("{r:?}") };
                let d = match r.get(1) {
                    Some(Value::Int(m)) => *m,
                    _ => -1,
                };
                out.push((id, d));
            }
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => return (out, first.unwrap_or(0)),
            }
        }
    }
}

fn near(lat: f64, lon: f64, km: f64) -> Vec<Value> {
    vec![
        Value::Int(deg(lat)),
        Value::Int(deg(lon)),
        Value::Int((km * 1000.0).round() as i64),
    ]
}

fn rect(s: f64, w: f64, n: f64, e: f64) -> Vec<Value> {
    [s, w, n, e].iter().map(|&x| Value::Int(deg(x))).collect()
}

#[test]
fn the_antimeridian_and_the_poles_are_no_edges() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("edges");
    let ids = a.add(&[
        (0.0, 179.999),
        (0.0, -179.999),
        (0.0, 180.0),
        (0.0, -180.0),
        (89.9999, 0.0),
        (89.9999, 180.0),
        (90.0, 45.0),
        (-90.0, -120.0),
        (-89.9999, 10.0),
        (0.0, 0.0),
    ]);
    // Autour de l'antiméridien : les deux côtés, 180 et −180 confondus.
    let (got, _) = a.all("near", &near(0.0, 180.0, 0.5));
    assert_eq!(got, [(ids[2], 0), (ids[3], 0), (ids[0], 111), (ids[1], 111)]);
    let (got, _) = a.all("near", &near(0.0, -179.9995, 0.2));
    assert_eq!(got, [(ids[1], 56), (ids[2], 56), (ids[3], 56), (ids[0], 167)]);
    // Au pôle : toutes les longitudes s'y rejoignent.
    let (got, _) = a.all("near", &near(90.0, -77.0, 0.1));
    assert_eq!(got, [(ids[6], 0), (ids[4], 11), (ids[5], 11)]);
    let (got, _) = a.all("near", &near(-90.0, 0.0, 0.02));
    assert_eq!(got, [(ids[7], 0), (ids[8], 11)]);
    // Rectangle qui passe l'antiméridien ; rectangle d'une ligne.
    let (got, _) = a.all("area", &rect(-1.0, 179.0, 1.0, -179.0));
    assert_eq!(
        got.iter().map(|x| x.0).collect::<Vec<_>>(),
        [ids[3], ids[2], ids[1], ids[0]]
    );
    let (got, _) = a.all("area", &rect(0.0, 180.0, 0.0, 180.0));
    assert_eq!(got.iter().map(|x| x.0).collect::<Vec<_>>(), [ids[2]]);
    let (got, _) = a.all("area", &rect(89.0, -180.0, 90.0, 180.0));
    assert_eq!(got.iter().map(|x| x.0).collect::<Vec<_>>(), [ids[6], ids[5], ids[4]]);
    // Tout le globe.
    let (got, _) = a.all("area", &rect(-90.0, -180.0, 90.0, 180.0));
    assert_eq!(got.len(), ids.len());
}

#[test]
fn equal_distances_page_by_id_and_cursors_stay_in_their_view() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("ties");
    let same = a.add(&[(45.0, 5.0); 5]);
    let far = a.add(&[(45.01, 5.0)]);
    let (got, _) = a.all("near", &near(45.0, 5.0, 2.0));
    let mut want: Vec<(u64, i64)> = same.iter().map(|&i| (i, 0)).collect();
    want.push((far[0], 1112));
    assert_eq!(got, want);
    // Les plus récentes d'abord.
    let (got, _) = a.all("near_new", &near(45.0, 5.0, 2.0));
    assert_eq!(got.first(), Some(&(far[0], 1112)));
    assert_eq!(got.len(), 6);
    // Un curseur d'une vue ne vaut pas pour l'autre ; un curseur avec une
    // zone nulle non plus.
    let c = a
        .view("near", &near(45.0, 5.0, 2.0), None)
        .unwrap()
        .next_cursor
        .unwrap();
    assert_eq!(
        a.view("near_new", &near(45.0, 5.0, 2.0), Some(&c)).err(),
        Some(ExecError::BadCursor)
    );
    let mut null_km = near(45.0, 5.0, 2.0);
    null_km[2] = Value::Null;
    assert_eq!(a.view("near", &null_km, Some(&c)).err(), Some(ExecError::BadCursor));
    assert!(a.view("near", &null_km, None).unwrap().rows.is_empty());
    // Un rayon plus petit que la distance du curseur : rien de plus.
    let c = a
        .view("near", &near(45.0, 5.0, 2.0), None)
        .unwrap()
        .next_cursor
        .unwrap();
    let rest = a.view("near", &near(45.0, 5.0, 0.001), Some(&c)).unwrap();
    assert_eq!(rest.rows.len(), 2);
}

#[test]
fn invalid_areas_are_refused() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("invalid");
    a.add(&[(1.0, 1.0)]);
    let bad = Some(ExecError::Failed("invalid_param".into()));
    for p in [
        near(90.000001, 0.0, 1.0),
        near(-90.5, 0.0, 1.0),
        near(0.0, 180.000001, 1.0),
        near(0.0, -181.0, 1.0),
        near(0.0, 0.0, 0.0),
        near(0.0, 0.0, -1.0),
        near(0.0, 0.0, 1000.001),
    ] {
        assert_eq!(a.view("near", &p, None).err(), bad, "{p:?}");
    }
    assert!(a.view("near", &near(0.0, 0.0, 1000.0), None).is_ok());
    assert!(a.view("near", &near(0.0, 0.0, 0.001), None).is_ok());
    for p in [
        rect(10.0, 0.0, 9.0, 1.0),
        rect(-91.0, 0.0, 9.0, 1.0),
        rect(0.0, 0.0, 9.0, 181.0),
    ] {
        assert_eq!(a.view("area", &p, None).err(), bad, "{p:?}");
    }
}

/// Une ville dense de 20 000 lieux dans un rayon d'environ 10 km : la
/// première page par distance lit le voisinage du centre ; par récence, la
/// zone entière, que le budget coupe.
#[test]
fn nearest_first_reads_the_neighbourhood_and_the_budget_cuts_the_rest() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("budget");
    let mut pts = Vec::new();
    let mut x = 0x1234_5678_u64;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let u = (x % 20_000) as f64 / 20_000.0 - 0.5;
        let v = ((x >> 20) % 20_000) as f64 / 20_000.0 - 0.5;
        pts.push((48.85 + u * 0.18, 2.35 + v * 0.27));
    }
    a.add(&pts);
    let first = a.view("near", &near(48.85, 2.35, 50.0), None).unwrap();
    assert_eq!(first.rows.len(), 2);
    assert!(first.rows_read < 400, "{} rows read", first.rows_read);
    // Rien ne manque : la dernière page atteint toute la ville.
    let (all, _) = a.all("near", &near(48.85, 2.35, 3.0));
    assert!(all.windows(2).all(|w| (w[0].1, w[0].0) < (w[1].1, w[1].0)));
    assert!(all.len() > 500 && all.iter().all(|&(_, d)| d <= 3000));
    lingot_exec::set_row_budget(2_000);
    let newest = a.view("near_new", &near(48.85, 2.35, 50.0), None).err();
    let nearest = a.view("near", &near(48.85, 2.35, 50.0), None);
    lingot_exec::set_row_budget(lingot_exec::ROW_BUDGET_DEFAULT);
    assert_eq!(newest, Some(ExecError::Failed("too_costly".into())));
    assert_eq!(nearest.unwrap().rows.len(), 2);
}
