//! Rapport n° 59 (10 décembre 2026), côté magasin : fichiers d'attente
//! retirés au démarrage (m5), quotas (G2, m3, m4), sauvegarde, restauration
//! et contrôle d'un magasin abîmé (M2).

use lingot_store::objects::{self, Spool};
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-store-r59-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// m5 : au démarrage, les fichiers d'attente d'un processus qui n'existe
/// plus sont retirés ; ceux d'un processus vivant et les autres fichiers
/// restent.
#[test]
fn m5_spool_files_of_a_dead_process_are_removed_at_start() {
    if !std::path::Path::new("/proc/self").exists() {
        return;
    }
    let dir = tmp("m5");
    // Aucun processus ne porte ce numéro (au-delà de `pid_max`).
    let dead = ["4194999-0-123.part", "4194999-17-999999999.part", "4294967000-3-1.part"];
    for name in dead {
        std::fs::write(dir.join(name), b"left by a killed server").unwrap();
    }
    // Un envoi en cours de ce processus, et des noms que Lingot n'écrit pas.
    let mut mine = Spool::create(&dir, 100).unwrap();
    mine.write(b"abc").unwrap();
    let init = "1-0-1.part";
    let foreign = ["notes.txt", "4194999-0.part", "4194999-0-1.part.bak", "x-0-1.part"];
    std::fs::write(dir.join(init), b"pid 1 is alive").unwrap();
    for name in foreign {
        std::fs::write(dir.join(name), b"not ours").unwrap();
    }
    assert_eq!(objects::sweep_spools(&dir), dead.len() as u64);
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left.len(), 2 + foreign.len(), "{left:?}");
    for name in dead {
        assert!(!left.iter().any(|l| l == name), "{name} is still there");
    }
    assert!(left.iter().any(|l| l == init));
    // Le fichier de ce processus sert encore.
    let done = mine.finish().unwrap();
    assert_eq!(std::fs::read(done.path()).unwrap(), b"abc");
    // Un dossier absent n'a rien à retirer.
    assert_eq!(objects::sweep_spools(&dir.join("missing")), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
