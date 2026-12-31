//! Version du langage (issue #14, 31 décembre 2026).
//!
//! Une application déclare la version du langage dans laquelle elle est
//! écrite : `lingot = "0.1"` en tête de `lingot.toml`. Sans la clé, elle est
//! en 0.1, la première version déclarée : tout ce qui a été écrit avant elle
//! l'est en 0.1. Un binaire lit une plage de versions, de `OLDEST` à
//! `CURRENT`. Un changement cassant ouvre une version ; `lingot upgrade`
//! réécrit une application d'une version à la suivante par les étapes de
//! `UPGRADES`, puis la vérifie.

use std::fmt;

/// Une version du langage : `majeure.mineure`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u16, pub u16);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0, self.1)
    }
}

impl Version {
    /// `"0.1"` : deux entiers décimaux sans zéro de tête, séparés par un
    /// point. Rien d'autre (ni `v`, ni troisième nombre, ni espace).
    pub fn parse(s: &str) -> Option<Version> {
        let (a, b) = s.split_once('.')?;
        let num = |t: &str| -> Option<u16> {
            if t.is_empty() || !t.bytes().all(|c| c.is_ascii_digit()) || (t.len() > 1 && t.starts_with('0')) {
                return None;
            }
            t.parse().ok()
        };
        Some(Version(num(a)?, num(b)?))
    }
}

/// La version que ce binaire écrit et lit.
pub const CURRENT: Version = Version(0, 1);
/// La plus ancienne version que ce binaire lit encore.
pub const OLDEST: Version = Version(0, 1);
/// La version d'une application qui ne déclare rien.
pub const UNDECLARED: Version = Version(0, 1);

/// Les fichiers texte d'une application, chemins relatifs à son dossier
/// (`lingot.toml`, `pages.lingot`, `templates/x.html`, `messages/fr.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files(pub Vec<(String, String)>);

impl Files {
    pub fn get(&self, path: &str) -> Option<&str> {
        self.0.iter().find(|(p, _)| p == path).map(|(_, t)| t.as_str())
    }
    pub fn set(&mut self, path: &str, text: String) {
        match self.0.iter_mut().find(|(p, _)| p == path) {
            Some(slot) => slot.1 = text,
            None => self.0.push((path.to_string(), text)),
        }
    }
}

/// Une étape : réécrit une application de `from` à `to`, et dit en une
/// ligne par changement ce qu'elle a fait (fichier, ligne, quoi). Une
/// réécriture qui ne peut pas se faire sans jugement ne réécrit pas : elle
/// le dit, et `lingot check` désigne ensuite l'endroit.
pub struct Upgrade {
    pub from: Version,
    pub to: Version,
    pub apply: fn(&mut Files) -> Vec<String>,
}

/// Les étapes connues de ce binaire, dans l'ordre des versions.
pub const UPGRADES: &[Upgrade] = &[];

/// La version déclarée par le texte de `lingot.toml` : `None` sans la clé,
/// `Err(valeur)` pour une valeur illisible. Seule une clé `lingot` hors de
/// toute section compte.
pub fn declared(toml: &str) -> Option<Result<Version, String>> {
    for line in toml.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            return None;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        if k.trim() != "lingot" {
            continue;
        }
        let v = v.trim();
        let v = v.split_once(" #").map_or(v, |(a, _)| a.trim_end());
        return Some(
            v.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .and_then(Version::parse)
                .ok_or_else(|| v.to_string()),
        );
    }
    None
}

/// Écrit `lingot = "<v>"` : remplace la valeur de la clé, ou ajoute la clé
/// en première ligne. Le reste du fichier est gardé à l'octet.
pub fn write_declared(toml: &str, v: Version) -> String {
    let line = format!("lingot = \"{v}\"");
    let mut out = String::with_capacity(toml.len() + line.len() + 1);
    let mut done = false;
    let mut in_section = false;
    for piece in toml.split_inclusive('\n') {
        let l = piece.trim();
        if l.starts_with('[') {
            in_section = true;
        }
        if !done && !in_section && l.split_once('=').is_some_and(|(k, _)| k.trim() == "lingot") {
            out.push_str(&line);
            if piece.ends_with('\n') {
                out.push('\n');
            }
            done = true;
        } else {
            out.push_str(piece);
        }
    }
    if done { out } else { format!("{line}\n{toml}") }
}

/// Ce que `upgrade` a fait.
#[derive(Debug, PartialEq, Eq)]
pub struct Upgraded {
    pub from: Version,
    pub to: Version,
    /// Une ligne par changement, étape par étape.
    pub notes: Vec<String>,
}

/// Pourquoi `upgrade` n'a rien fait.
#[derive(Debug, PartialEq, Eq)]
pub enum UpgradeError {
    /// `lingot.toml` manque.
    NoConfig,
    /// La valeur de `lingot` est illisible.
    Unreadable(String),
    /// La version déclarée est plus récente que ce binaire.
    Newer(Version),
    /// Aucune étape ne mène de cette version à la suivante.
    NoPath(Version),
}

impl UpgradeError {
    /// Message et correction proposée, en anglais comme ceux du compilateur.
    pub fn text(&self) -> (String, String) {
        match self {
            UpgradeError::NoConfig => (
                "`lingot.toml` is missing".into(),
                "run `lingot upgrade` on the folder that holds `lingot.toml`".into(),
            ),
            UpgradeError::Unreadable(v) => (
                format!("`lingot = {v}` is not a language version"),
                format!("write `lingot = \"{CURRENT}\"`"),
            ),
            UpgradeError::Newer(v) => (
                format!("the app is written in Lingot language {v}; this binary reads {OLDEST} to {CURRENT}"),
                format!("use a binary that reads {v} (`lingot version` prints the versions a binary reads)"),
            ),
            UpgradeError::NoPath(v) => (
                format!("this binary has no step from language {v}"),
                format!("upgrade with an older binary that reads {v} first, then with this one"),
            ),
        }
    }
}

/// Réécrit `files` de sa version déclarée jusqu'à `CURRENT` avec `UPGRADES`.
pub fn upgrade(files: &mut Files) -> Result<Upgraded, UpgradeError> {
    upgrade_with(files, UPGRADES, CURRENT)
}

/// `upgrade` sur une chaîne donnée (essais).
pub fn upgrade_with(files: &mut Files, steps: &[Upgrade], current: Version) -> Result<Upgraded, UpgradeError> {
    let toml = files.get("lingot.toml").ok_or(UpgradeError::NoConfig)?.to_string();
    let from = match declared(&toml) {
        None => UNDECLARED,
        Some(Ok(v)) => v,
        Some(Err(v)) => return Err(UpgradeError::Unreadable(v)),
    };
    if from > current {
        return Err(UpgradeError::Newer(from));
    }
    // La chaîne entière d'abord : une étape manquante ne laisse jamais une
    // application à moitié réécrite.
    let mut chain = Vec::new();
    let mut at = from;
    while at < current {
        let Some(step) = steps.iter().find(|s| s.from == at && s.to > at) else {
            return Err(UpgradeError::NoPath(at));
        };
        chain.push(step);
        at = step.to;
    }
    let mut notes = Vec::new();
    for step in chain {
        for n in (step.apply)(files) {
            notes.push(format!("{}→{}: {n}", step.from, step.to));
        }
    }
    let toml = files.get("lingot.toml").unwrap_or_default().to_string();
    if declared(&toml) != Some(Ok(current)) {
        files.set("lingot.toml", write_declared(&toml, current));
        notes.push(format!("lingot.toml: declares `lingot = \"{current}\"`"));
    }
    Ok(Upgraded {
        from,
        to: current,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(toml: &str) -> Files {
        Files(vec![
            ("lingot.toml".into(), toml.into()),
            ("pages.lingot".into(), "page / view home template \"home\"\n".into()),
        ])
    }

    #[test]
    fn versions_are_read_strictly() {
        assert_eq!(Version::parse("0.1"), Some(Version(0, 1)));
        assert_eq!(Version::parse("1.12"), Some(Version(1, 12)));
        for bad in ["", "1", "0.1.0", "v0.1", "01.1", "0.01", " 0.1", "0.x", "0."] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(Version(0, 9) < Version(0, 10) && Version(0, 10) < Version(1, 0));
    }

    #[test]
    fn the_declaration_is_a_top_level_key() {
        assert_eq!(declared("name = \"a\"\n"), None);
        assert_eq!(declared("lingot = \"0.1\"\nname = \"a\"\n"), Some(Ok(Version(0, 1))));
        assert_eq!(declared("lingot = \"0.1\" # langage\n"), Some(Ok(Version(0, 1))));
        assert_eq!(declared("lingot = 0.1\n"), Some(Err("0.1".into())));
        assert_eq!(declared("name = \"a\"\n[server]\nlingot = \"0.1\"\n"), None);
    }

    #[test]
    fn writing_the_declaration_keeps_the_rest_byte_for_byte() {
        let t = "name = \"a\"\n\n[server]\nport = 8080\n";
        assert_eq!(write_declared(t, Version(0, 1)), format!("lingot = \"0.1\"\n{t}"));
        let t = "# app\nlingot = \"0.1\"\nname = \"a\"\n[server]\nlingot = \"x\"\n";
        assert_eq!(
            write_declared(t, Version(0, 2)),
            "# app\nlingot = \"0.2\"\nname = \"a\"\n[server]\nlingot = \"x\"\n"
        );
    }

    #[test]
    fn upgrading_a_current_app_only_declares_its_version() {
        let mut f = app("name = \"a\"\n");
        let u = upgrade(&mut f).unwrap();
        assert_eq!((u.from, u.to), (UNDECLARED, CURRENT));
        assert_eq!(
            f.get("lingot.toml"),
            Some(format!("lingot = \"{CURRENT}\"\nname = \"a\"\n").as_str())
        );
        assert_eq!(u.notes.len(), 1);
        // Une seconde fois : rien à faire.
        let before = f.clone();
        assert!(upgrade(&mut f).unwrap().notes.is_empty());
        assert_eq!(f, before);
    }

    fn rename_home(f: &mut Files) -> Vec<String> {
        let text = f.get("pages.lingot").unwrap_or_default().to_string();
        if !text.contains("view home") {
            return Vec::new();
        }
        f.set("pages.lingot", text.replace("view home", "view index"));
        vec!["pages.lingot: `home` renamed `index`".into()]
    }

    fn nothing(_: &mut Files) -> Vec<String> {
        Vec::new()
    }

    #[test]
    fn steps_run_in_order_up_to_the_current_version() {
        let steps = [
            Upgrade {
                from: Version(0, 2),
                to: Version(0, 3),
                apply: nothing,
            },
            Upgrade {
                from: Version(0, 1),
                to: Version(0, 2),
                apply: rename_home,
            },
        ];
        let mut f = app("lingot = \"0.1\"\nname = \"a\"\n");
        let u = upgrade_with(&mut f, &steps, Version(0, 3)).unwrap();
        assert_eq!(u.notes[0], "0.1→0.2: pages.lingot: `home` renamed `index`");
        assert_eq!(f.get("pages.lingot"), Some("page / view index template \"home\"\n"));
        assert_eq!(declared(f.get("lingot.toml").unwrap()), Some(Ok(Version(0, 3))));
    }

    #[test]
    fn refusals_change_nothing() {
        let steps = [Upgrade {
            from: Version(0, 2),
            to: Version(0, 3),
            apply: nothing,
        }];
        for (toml, err) in [
            ("lingot = \"9.0\"\n", UpgradeError::Newer(Version(9, 0))),
            ("lingot = \"zero\"\n", UpgradeError::Unreadable("\"zero\"".into())),
            ("lingot = \"0.1\"\n", UpgradeError::NoPath(Version(0, 1))),
        ] {
            let mut f = app(toml);
            let before = f.clone();
            assert_eq!(upgrade_with(&mut f, &steps, Version(0, 3)), Err(err));
            assert_eq!(f, before);
        }
        // Une étape manquante au milieu de la chaîne : la première, qui
        // existe, n'a pas été appliquée.
        let steps = [Upgrade {
            from: Version(0, 1),
            to: Version(0, 2),
            apply: rename_home,
        }];
        let mut f = app("lingot = \"0.1\"\n");
        let before = f.clone();
        assert_eq!(
            upgrade_with(&mut f, &steps, Version(0, 3)),
            Err(UpgradeError::NoPath(Version(0, 2)))
        );
        assert_eq!(f, before);
        let mut f = Files(vec![("pages.lingot".into(), String::new())]);
        assert_eq!(upgrade(&mut f), Err(UpgradeError::NoConfig));
    }
}
