//! Mesures du processus, lues dans `/proc/self` (Linux). Ailleurs : zéro.

/// (mémoire résidente en octets, temps CPU consommé en microsecondes,
/// nombre de fils).
pub fn process() -> (u64, u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let rss = field("VmRSS:") * 1024;
    let threads = field("Threads:");
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    (rss, cpu_micros(&stat), threads)
}

/// `utime + stime` de `/proc/self/stat`, en microsecondes. Les champs
/// suivent le nom du programme entre parenthèses (qui peut contenir des
/// espaces) ; ils sont en tops d'horloge `USER_HZ`, fixé à 100 par l'ABI
/// de Linux pour `/proc`.
pub fn cpu_micros(stat: &str) -> u64 {
    let Some(rest) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
        return 0;
    };
    let f: Vec<&str> = rest.split_whitespace().collect();
    // Après `)` : état (3), ..., utime (14), stime (15).
    let tick = |i: usize| f.get(i - 3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    (tick(14) + tick(15)) * 10_000
}

#[cfg(test)]
mod tests {
    #[test]
    fn cpu_time_is_read_after_the_program_name() {
        let stat = "1234 (lingot (x) y) S 1 2 3 4 5 6 7 8 9 10 250 50 0 0 20 0 9 0";
        assert_eq!(super::cpu_micros(stat), 300 * 10_000);
        assert_eq!(super::cpu_micros("garbage"), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_process_has_memory_and_threads() {
        let (rss, _, threads) = super::process();
        assert!(rss > 0 && threads > 0);
    }
}
