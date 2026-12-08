//! Séries à pas fixe.
//!
//! Trois résolutions pour l'ensemble du serveur (10 s sur 1 h, 1 min sur
//! 24 h, 1 h sur 30 jours) et deux par route (1 min sur 1 h, 1 h sur 7
//! jours). Chaque série est un anneau dont la case `i` porte le numéro de
//! pas absolu qu'elle couvre (`instant / pas`) : une case périmée se
//! reconnaît, un redémarrage reprend l'anneau tel quel, et un trou (serveur
//! arrêté) reste un trou.
//!
//! L'échantillonneur copie les compteurs cumulés toutes les 10 s
//! (`Snap`). Une case se ferme quand son pas est fini : elle reçoit la
//! différence entre la copie de fin et celle de début, et les percentiles
//! de l'histogramme de cette différence. Rien n'est recalculé d'une
//! résolution à l'autre.

use super::hist::{self, Counts};
use super::{RouteSnap, Routes};

/// (pas en secondes, nombre de cases) des séries du serveur.
pub const RES: [(u64, usize); 3] = [(10, 360), (60, 1440), (3600, 720)];
/// (pas en secondes, nombre de cases) des séries par route.
pub const ROUTE_RES: [(u64, usize); 2] = [(60, 60), (3600, 168)];
/// Routes suivies en séries au plus ; au-delà, compteurs seulement.
pub const MAX_ROUTE_SERIES: usize = 256;

/// Valeurs d'une case des séries du serveur.
pub const G: usize = 24;
pub const METRICS: [&str; G] = [
    "requests",
    "errors_5xx",
    "refused",
    "not_found",
    "failed",
    "p50_us",
    "p95_us",
    "p99_us",
    "read_us",
    "write_us",
    "commits",
    "writes",
    "commit_p95_us",
    "commit_us",
    "live_streams",
    "sessions",
    "db_bytes",
    "rss_bytes",
    "cpu_permille",
    "effects_pending",
    "effects_failed",
    "effects_retries",
    "batches_pending",
    "batches_failed",
];
pub const REQUESTS: usize = 0;
pub const ERRORS_5XX: usize = 1;
pub const REFUSED: usize = 2;
pub const NOT_FOUND: usize = 3;
pub const FAILED: usize = 4;
pub const P50: usize = 5;
pub const P95: usize = 6;
pub const P99: usize = 7;
pub const READ_US: usize = 8;
pub const WRITE_US: usize = 9;
pub const COMMITS: usize = 10;
pub const WRITES: usize = 11;
pub const COMMIT_P95: usize = 12;
pub const COMMIT_US: usize = 13;
pub const LIVE: usize = 14;
pub const SESSIONS: usize = 15;
pub const DB_BYTES: usize = 16;
pub const RSS: usize = 17;
pub const CPU: usize = 18;
pub const EFFECTS_PENDING: usize = 19;
pub const EFFECTS_FAILED: usize = 20;
pub const EFFECTS_RETRIES: usize = 21;
pub const BATCHES_PENDING: usize = 22;
pub const BATCHES_FAILED: usize = 23;

/// Valeurs d'une case des séries d'une route.
pub const R: usize = 6;
pub const ROUTE_METRICS: [&str; R] = ["requests", "errors_5xx", "refused", "failed", "p95_us", "total_us"];

/// Un anneau de cases (numéro de pas, valeurs).
#[derive(Clone, Debug)]
pub struct Ring<const N: usize> {
    pub step: u64,
    pub(crate) slots: Vec<Option<(u64, [u64; N])>>,
}

impl<const N: usize> Ring<N> {
    pub fn new(step: u64, cap: usize) -> Self {
        Ring {
            step,
            slots: vec![None; cap],
        }
    }

    pub fn put(&mut self, idx: u64, v: [u64; N]) {
        let cap = self.slots.len() as u64;
        self.slots[(idx % cap) as usize] = Some((idx, v));
    }

    pub fn get(&self, idx: u64) -> Option<&[u64; N]> {
        let cap = self.slots.len() as u64;
        match &self.slots[(idx % cap) as usize] {
            Some((i, v)) if *i == idx => Some(v),
            _ => None,
        }
    }

    /// Les `n` cases qui finissent au pas `last` compris, de la plus
    /// ancienne à la plus récente : (début du pas en secondes, valeurs).
    pub fn window(&self, last: u64, n: usize) -> Vec<(u64, Option<[u64; N]>)> {
        let n = n.min(self.slots.len()) as u64;
        let first = (last + 1).saturating_sub(n);
        (first..=last).map(|i| (i * self.step, self.get(i).copied())).collect()
    }

    /// Cases occupées, dans l'ordre des pas.
    pub fn entries(&self) -> Vec<(u64, [u64; N])> {
        let mut v: Vec<(u64, [u64; N])> = self.slots.iter().flatten().copied().collect();
        v.sort_by_key(|e| e.0);
        v
    }
}

/// Séries d'une route, retrouvées par son nom.
#[derive(Clone, Debug)]
pub struct RouteSeries {
    pub name: String,
    pub kind: super::Kind,
    pub rings: Vec<Ring<R>>,
}

impl RouteSeries {
    pub fn new(name: String, kind: super::Kind) -> RouteSeries {
        RouteSeries {
            name,
            kind,
            rings: ROUTE_RES.iter().map(|(s, c)| Ring::new(*s, *c)).collect(),
        }
    }
}

/// Compteurs cumulés du serveur, copiés à un instant.
pub const C: usize = 13;
#[derive(Clone, Debug, Default)]
pub struct Snap {
    /// requests, 5xx, refused, 404, failed, read_us, write_us, commits,
    /// writes, commit_us, effect_failures, effect_retries, cpu_us.
    pub c: [u64; C],
    pub hist: Counts,
    pub commit_hist: Counts,
    pub routes: Vec<RouteSnap>,
    /// Instant de la copie, en microsecondes Unix.
    pub at: i64,
}

impl Snap {
    /// Les compteurs de requêtes viennent des routes ; les autres sont
    /// donnés par l'appelant (`c[7..]`).
    pub fn from_routes(routes: Vec<RouteSnap>, rest: [u64; C - 7], commit_hist: Counts, at: i64) -> Snap {
        let mut c = [0u64; C];
        let mut h = vec![0; hist::BUCKETS];
        for r in &routes {
            c[0] += r.requests();
            c[1] += r.status[7];
            c[2] += r.refused();
            c[3] += r.status[4];
            c[4] += r.failed;
            c[5] += r.read_us;
            c[6] += r.write_us;
            hist::add(&mut h, &r.hist);
        }
        c[7..].copy_from_slice(&rest);
        Snap {
            c,
            hist: h,
            commit_hist,
            routes,
            at,
        }
    }
}

/// Valeurs instantanées au moment de fermer une case.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub live_streams: u64,
    pub sessions: u64,
    pub db_bytes: u64,
    pub rss_bytes: u64,
    pub effects_pending: u64,
    pub batches_pending: u64,
    pub batches_failed: u64,
}

#[derive(Default)]
pub struct Series {
    pub global: Vec<Ring<G>>,
    pub routes: Vec<RouteSeries>,
    /// Copie au début de la case en cours, par résolution.
    starts: Vec<Snap>,
    /// Numéro de la case en cours, par résolution (0 : pas encore commencé).
    pub(crate) cur: [u64; 3],
    /// Table des routes suivie (adresse), et rang de série de chacune.
    table: usize,
    map: Vec<Option<usize>>,
}

impl Series {
    pub fn empty() -> Series {
        Series {
            global: RES.iter().map(|(s, c)| Ring::new(*s, *c)).collect(),
            ..Default::default()
        }
    }

    fn ensure(&mut self) {
        if self.global.len() != RES.len() {
            self.global = RES.iter().map(|(s, c)| Ring::new(*s, *c)).collect();
        }
    }

    /// Rattache la table des routes : chaque route retrouve sa série par
    /// son nom, ou en reçoit une (dans la limite de `MAX_ROUTE_SERIES`).
    fn attach(&mut self, routes: &Routes) {
        self.map = routes
            .list
            .iter()
            .map(|r| {
                if let Some(i) = self.routes.iter().position(|s| *s.name == *r.name) {
                    self.routes[i].kind = r.kind;
                    return Some(i);
                }
                if self.routes.len() >= MAX_ROUTE_SERIES {
                    return None;
                }
                self.routes.push(RouteSeries::new(r.name.to_string(), r.kind));
                Some(self.routes.len() - 1)
            })
            .collect();
    }

    /// Un relevé. `table` identifie la table des routes de `snap` ; `secs`
    /// est l'instant du relevé en secondes Unix.
    pub fn tick(&mut self, routes: &Routes, table: usize, snap: Snap, now: Now, secs: u64) {
        self.ensure();
        if table != self.table || self.map.len() != routes.list.len() {
            // Nouvelle table (démarrage, rechargement) : les cases en cours
            // repartent de cette copie.
            self.attach(routes);
            self.table = table;
            self.starts = vec![snap.clone(); RES.len()];
            for (r, (step, _)) in RES.iter().enumerate() {
                self.cur[r] = secs / step;
            }
            return;
        }
        for (r, (step, _)) in RES.iter().enumerate() {
            let idx = secs / step;
            if idx == self.cur[r] {
                continue;
            }
            let start = &self.starts[r];
            let point = global_point(&snap, start, &now);
            self.global[r].put(self.cur[r], point);
            if r >= 1 {
                for (ti, si) in self.map.iter().enumerate() {
                    let (Some(si), Some(a), Some(b)) = (si, snap.routes.get(ti), start.routes.get(ti)) else {
                        continue;
                    };
                    let p = route_point(a, b);
                    self.routes[*si].rings[r - 1].put(self.cur[r], p);
                }
            }
            self.starts[r] = snap.clone();
            self.cur[r] = idx;
        }
    }

    /// Dernière case fermée d'une résolution.
    pub fn last_closed(&self, r: usize, secs: u64) -> u64 {
        (secs / RES[r].0).saturating_sub(1)
    }

    /// Mémoire tenue par les séries, en octets (ordre de grandeur).
    pub fn bytes(&self) -> usize {
        let g: usize = self.global.iter().map(|r| r.slots.len() * (16 + 8 * G)).sum();
        let routes: usize = self
            .routes
            .iter()
            .map(|s| s.name.len() + s.rings.iter().map(|r| r.slots.len() * (16 + 8 * R)).sum::<usize>())
            .sum();
        let starts: usize = self
            .starts
            .iter()
            .map(|s| 8 * (C + s.hist.len() + s.commit_hist.len()) + s.routes.len() * (8 * (13 + hist::BUCKETS)))
            .sum();
        g + routes + starts
    }
}

fn global_point(a: &Snap, b: &Snap, now: &Now) -> [u64; G] {
    let d = |i: usize| a.c[i].saturating_sub(b.c[i]);
    let h = hist::minus(&a.hist, &b.hist);
    let ch = hist::minus(&a.commit_hist, &b.commit_hist);
    let wall = (a.at - b.at).max(1) as u64;
    let mut p = [0u64; G];
    p[REQUESTS] = d(0);
    p[ERRORS_5XX] = d(1);
    p[REFUSED] = d(2);
    p[NOT_FOUND] = d(3);
    p[FAILED] = d(4);
    p[P50] = hist::percentile(&h, 0.50);
    p[P95] = hist::percentile(&h, 0.95);
    p[P99] = hist::percentile(&h, 0.99);
    p[READ_US] = d(5);
    p[WRITE_US] = d(6);
    p[COMMITS] = d(7);
    p[WRITES] = d(8);
    p[COMMIT_P95] = hist::percentile(&ch, 0.95);
    p[COMMIT_US] = d(9);
    p[LIVE] = now.live_streams;
    p[SESSIONS] = now.sessions;
    p[DB_BYTES] = now.db_bytes;
    p[RSS] = now.rss_bytes;
    p[CPU] = d(12) * 1000 / wall;
    p[EFFECTS_PENDING] = now.effects_pending;
    p[EFFECTS_FAILED] = d(10);
    p[EFFECTS_RETRIES] = d(11);
    p[BATCHES_PENDING] = now.batches_pending;
    p[BATCHES_FAILED] = now.batches_failed;
    p
}

fn route_point(a: &RouteSnap, b: &RouteSnap) -> [u64; R] {
    let h = hist::minus(&a.hist, &b.hist);
    [
        a.requests().saturating_sub(b.requests()),
        a.status[7].saturating_sub(b.status[7]),
        a.refused().saturating_sub(b.refused()),
        a.failed.saturating_sub(b.failed),
        hist::percentile(&h, 0.95),
        a.total_us.saturating_sub(b.total_us),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_its_steps_and_forgets_stale_slots() {
        let mut r: Ring<1> = Ring::new(10, 4);
        for i in 100..110 {
            r.put(i, [i]);
        }
        assert_eq!(r.get(109), Some(&[109]));
        assert_eq!(r.get(105), None, "overwritten by a later step");
        let w = r.window(109, 6);
        assert_eq!(w.len(), 4, "a window never exceeds the ring");
        assert_eq!(w[0], (1060, Some([106])));
        assert_eq!(r.entries().len(), 4);
    }

    #[test]
    fn a_window_over_a_gap_shows_the_gap() {
        let mut r: Ring<1> = Ring::new(60, 10);
        r.put(5, [1]);
        r.put(8, [2]);
        let w = r.window(8, 4);
        assert_eq!(
            w.iter().map(|e| e.1.is_some()).collect::<Vec<_>>(),
            [true, false, false, true]
        );
    }
}
