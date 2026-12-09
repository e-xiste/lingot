//! Après le rapport n° 34 : un champ `type="password"` d'un gabarit rend son
//! paramètre secret, quel que soit son nom ; la correction d'E0505 pour un
//! fichier ne propose pas un champ de mot de passe ; `[data] backup_dir` ne
//! peut être ni `/`, ni le dossier du fichier de données, ni ce fichier.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"pins\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/pins.redb\"\n";

const SOURCE: &str = "
table pins (id id primary key, label text not null, code text not null, f file);
action set_pin(label text, code text, f file) as
begin
  insert into pins (label, code, f) values (:label, :code, :f);
end;
policy set_pin: public;
page \"/login\" () render \"login.html\";
page \"/\" () render \"pin.html\";
";

const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>in</button></form>";

fn errors(toml: &str, pin: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), LOGIN.into()), ("pin.html".into(), pin.into())],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

fn form(code_field: &str, extra: &str) -> String {
    format!(
        "<form lingot-action=\"set_pin\"><input name=\"label\" value=\"{{{{request.input.label}}}}\">{code_field}<input type=\"file\" name=\"f\">{extra}<button>ok</button></form>"
    )
}

#[test]
fn a_password_field_makes_its_parameter_secret_whatever_its_name() {
    // Champ ordinaire : réécrit.
    let ok = form("<input name=\"code\" value=\"{{request.input.code}}\">", "");
    assert_eq!(errors(TOML, &ok), []);
    // `type="password"`, quelle que soit la casse : secret. (Le `type`
    // calculé, secret jusqu'au rapport n° 35, est désormais refusé par
    // E0507 : voir `a_field_type_is_read_as_the_browser_reads_it`.)
    for field in [
        "<input type=\"password\" name=\"code\" value=\"{{request.input.code}}\">",
        "<input type=\"PassWord\" name=\"code\" value=\"{{request.input.code}}\">",
    ] {
        let errs = errors(TOML, &form(field, ""));
        assert_eq!(errs.len(), 1, "{field}: {errs:?}");
        assert_eq!(errs[0].0, "E0505", "{errs:?}");
        assert!(errs[0].1.contains("request.input.code"), "{errs:?}");
    }
    // Le même paramètre écrit ailleurs dans la page, par un champ de mot de
    // passe d'un autre formulaire : secret aussi.
    let two = format!(
        "{}{}",
        form("<input type=\"password\" name=\"code\">", ""),
        "<p>{{request.input.code}}</p>"
    );
    let errs = errors(TOML, &two);
    assert_eq!(errs.iter().map(|e| e.0).collect::<Vec<_>>(), ["E0505"], "{errs:?}");
}

/// Rapport n° 35, B3 : le navigateur décode les références HTML et garde le
/// premier `type` ; Lingot lit la valeur de même, et refuse un `type` en
/// double ou calculé sur un `<input>`.
#[test]
fn a_field_type_is_read_as_the_browser_reads_it() {
    // Références décodées, casse ignorée, référence inconnue : secret.
    for ty in [
        "&#112;assword",
        "&#x50;ASSWORD",
        "&#X70;assword",
        "pass&shy;word",
        " password ",
    ] {
        let field = format!("<input type=\"{ty}\" name=\"code\" value=\"{{{{request.input.code}}}}\">");
        let errs = errors(TOML, &form(&field, ""));
        assert_eq!(
            errs.iter().map(|e| e.0).collect::<Vec<_>>(),
            ["E0505"],
            "{ty}: {errs:?}"
        );
        assert!(errs[0].1.contains("request.input.code"), "{errs:?}");
    }
    // Une référence qui ne donne pas `password` : champ ordinaire.
    let field = "<input type=\"&#116;ext\" name=\"code\" value=\"{{request.input.code}}\">";
    assert_eq!(errors(TOML, &form(field, "")), []);
    // Deux `type`, quel que soit l'ordre ou la casse ; `type` calculé : E0507.
    for field in [
        "<input type=\"password\" type=\"text\" name=\"code\">",
        "<input TYPE=\"text\" type=\"password\" name=\"code\">",
        "<input type=\"text\" Type=\"text\" name=\"code\">",
        "<input type=\"{{request.error}}\" name=\"code\" value=\"{{request.input.code}}\">",
    ] {
        let errs = errors(TOML, &form(field, ""));
        assert_eq!(errs.len(), 1, "{field}: {errs:?}");
        assert_eq!(errs[0].0, "E0507", "{field}: {errs:?}");
        assert!(errs[0].2.contains("type"), "{errs:?}");
    }
    // Un `type` sur un autre élément n'est pas concerné par E0507 ; depuis
    // le rapport n° 52 (Mo1), tout attribut répété est refusé (E0501).
    let twice = form(
        "<input name=\"code\">",
        "<button type=\"submit\" type=\"submit\">x</button>",
    );
    let errs = errors(TOML, &twice);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "E0501", "{errs:?}");
}

#[test]
fn the_fix_for_a_file_does_not_suggest_a_password_field() {
    let page = form("<input name=\"code\">", "<p>{{request.input.f}}</p>");
    let errs = errors(TOML, &page);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "E0505");
    assert!(!errs[0].2.contains("type=\"password\""), "{errs:?}");
    assert!(errs[0].2.contains("request.error_field == 'f'"), "{errs:?}");
}

#[test]
fn backup_dir_needs_a_folder_of_its_own() {
    let page = form("<input name=\"code\">", "");
    for dir in ["/", "//", "data", "./data/", "data/pins.redb", "data/x/../pins.redb"] {
        let errs = errors(&format!("{TOML}backup_dir = \"{dir}\"\n"), &page);
        assert_eq!(errs.len(), 1, "{dir}: {errs:?}");
        assert_eq!(errs[0].0, "E0130", "{dir}: {errs:?}");
        assert!(errs[0].1.contains("backup_dir"), "{errs:?}");
        assert!(errs[0].2.contains("data/backups"), "{errs:?}");
    }
    for dir in ["data/backups", "/var/backups/pins", "backups", "data/pins.redb.d"] {
        assert_eq!(errors(&format!("{TOML}backup_dir = \"{dir}\"\n"), &page), [], "{dir}");
    }
    // Fichier de données à la racine du processus : `.` est son dossier.
    let flat = TOML.replace("data/pins.redb", "pins.redb");
    let errs = errors(&format!("{flat}backup_dir = \".\"\n"), &page);
    assert_eq!(errs.len(), 1, "{errs:?}");
}
