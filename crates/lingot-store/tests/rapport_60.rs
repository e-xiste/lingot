//! Rapport n° 60 (10 décembre 2026), magasin d'objets : les fichiers
//! d'attente laissés par un arrêt brutal sont retirés au démarrage même
//! quand le serveur porte toujours le même numéro de processus (m9, un
//! conteneur).

use lingot_store::objects::{self, Spool};

#[test]
fn m9_a_leftover_of_the_same_pid_is_swept_at_start() {
    if !std::path::Path::new("/proc/self").exists() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lingot-store-r60-m9-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let me = std::process::id();
    // Écrit par « ce » numéro de processus avant que ce processus n'existe :
    // le serveur d'avant, dans un conteneur.
    let leftover = dir.join(format!("{me}-0-903230595.part"));
    std::fs::write(&leftover, b"left by the server killed before this one").unwrap();
    // Sa date ne compte pas : écrit à l'instant, il reste un fichier que ce
    // processus n'a pas créé (la première version comparait des dates, et
    // retirait parfois l'envoi en cours, daté par l'horloge grossière du
    // noyau quelques millisecondes avant sa création).
    // Un envoi en cours de ce processus, et un nom que Lingot n'écrit pas.
    let mut mine = Spool::create(&dir, 100).unwrap();
    mine.write(b"abc").unwrap();
    std::fs::write(dir.join("notes.txt"), b"not ours").unwrap();
    // Le nettoyage ordinaire n'y touche pas : le numéro est vivant.
    assert_eq!(objects::sweep_spools(&dir), 0);
    assert!(leftover.exists());
    assert_eq!(objects::sweep_spools_at_start(&dir), 1);
    assert!(!leftover.exists());
    assert!(dir.join("notes.txt").exists());
    let done = mine.finish().unwrap();
    assert_eq!(std::fs::read(done.path()).unwrap(), b"abc");
    let _ = std::fs::remove_dir_all(&dir);
}
