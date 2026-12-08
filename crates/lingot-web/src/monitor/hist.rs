//! Histogramme de durées à seaux fixes, sans verrou.
//!
//! Seaux log-linéaires : les valeurs de 0 à 7 µs ont chacune le leur ; au
//! delà, chaque octave [2^k, 2^(k+1)) est coupée en 8 seaux égaux. La
//! dernière octave suivie commence à 2^28 µs (environ 4 min 28 s) ; tout ce
//! qui la dépasse tombe dans le dernier seau. Un percentile est rendu au
//! milieu de son seau : l'écart à la valeur exacte est d'au plus un
//! seizième de la valeur (6,25 %), plus 1 µs sous 8 µs.
//!
//! Écrire coûte une addition atomique `Relaxed` ; lire copie les seaux.

use std::sync::atomic::{AtomicU64, Ordering};

/// Nombre de seaux : 8 exacts, puis 8 par octave de 2^3 à 2^28 µs.
pub const BUCKETS: usize = 8 + 26 * 8;

/// Seau d'une durée en microsecondes.
pub fn bucket(us: u64) -> usize {
    if us < 8 {
        return us as usize;
    }
    let octave = 63 - us.leading_zeros() as usize; // ≥ 3
    let sub = ((us >> (octave - 3)) & 7) as usize;
    (8 + (octave - 3) * 8 + sub).min(BUCKETS - 1)
}

/// Bornes [basse, haute) d'un seau, en microsecondes.
pub fn bounds(i: usize) -> (u64, u64) {
    if i < 8 {
        return (i as u64, i as u64 + 1);
    }
    let octave = (i - 8) / 8 + 3;
    let sub = ((i - 8) % 8) as u64;
    ((8 + sub) << (octave - 3), (9 + sub) << (octave - 3))
}

/// Valeur rendue pour un seau : son milieu.
pub fn mid(i: usize) -> u64 {
    let (lo, hi) = bounds(i);
    if i < 8 { lo } else { (lo + hi) / 2 }
}

/// Le percentile `q` (0 < q ≤ 1) de comptes par seau ; 0 sans valeur.
pub fn percentile(counts: &[u64], q: f64) -> u64 {
    let total: u64 = counts.iter().sum();
    if total == 0 {
        return 0;
    }
    // Rang du plus petit échantillon dont la part cumulée atteint `q`.
    let rank = ((q * total as f64).ceil() as u64).clamp(1, total);
    let mut seen = 0;
    for (i, c) in counts.iter().enumerate() {
        seen += c;
        if seen >= rank {
            return mid(i);
        }
    }
    mid(counts.len() - 1)
}

/// Comptes copiés d'un histogramme : soustraire deux copies donne ce qui
/// est arrivé entre elles.
pub type Counts = Vec<u64>;

/// `a - b`, seau par seau (jamais négatif).
pub fn minus(a: &[u64], b: &[u64]) -> Counts {
    a.iter()
        .zip(b.iter().chain(std::iter::repeat(&0)))
        .map(|(x, y)| x.saturating_sub(*y))
        .collect()
}

/// Ajoute `b` à `a`, seau par seau.
pub fn add(a: &mut [u64], b: &[u64]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
}

pub struct Hist(Box<[AtomicU64]>);

impl Default for Hist {
    fn default() -> Self {
        Hist((0..BUCKETS).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Hist {
    pub fn record(&self, us: u64) {
        self.0[bucket(us)].fetch_add(1, Ordering::Relaxed);
    }

    pub fn counts(&self) -> Counts {
        self.0.iter().map(|c| c.load(Ordering::Relaxed)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_are_contiguous_and_cover_their_values() {
        let mut prev_hi = 0;
        for i in 0..BUCKETS {
            let (lo, hi) = bounds(i);
            assert_eq!(lo, prev_hi, "bucket {i}");
            assert!(hi > lo);
            prev_hi = hi;
            if i < BUCKETS - 1 {
                assert_eq!(bucket(lo), i);
                assert_eq!(bucket(hi - 1), i);
            }
        }
        assert_eq!(bucket(u64::MAX), BUCKETS - 1);
    }

    #[test]
    fn a_value_reads_back_within_a_sixteenth() {
        for v in [1u64, 7, 8, 9, 15, 100, 999, 1_234, 54_321, 1_000_000, 200_000_000] {
            let got = mid(bucket(v));
            let err = got.abs_diff(v) as f64;
            assert!(err <= v as f64 / 16.0 + 1.0, "{v} -> {got}");
        }
    }

    #[test]
    fn percentiles_of_a_uniform_range_are_within_tolerance() {
        let h = Hist::default();
        for v in 1..=10_000u64 {
            h.record(v);
        }
        let c = h.counts();
        for (q, want) in [(0.5, 5_000.0), (0.95, 9_500.0), (0.99, 9_900.0)] {
            let got = percentile(&c, q) as f64;
            assert!((got - want).abs() / want <= 0.0625, "p{q}: {got} vs {want}");
        }
        assert_eq!(percentile(&vec![0; BUCKETS], 0.5), 0);
    }

    #[test]
    fn differences_give_what_happened_between_two_copies() {
        let h = Hist::default();
        h.record(10);
        let a = h.counts();
        h.record(10);
        h.record(5_000);
        let d = minus(&h.counts(), &a);
        assert_eq!(d.iter().sum::<u64>(), 2);
        assert_eq!(d[bucket(5_000)], 1);
    }
}
