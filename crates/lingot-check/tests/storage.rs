//! `[storage]` (10 décembre 2026) : le magasin d'objets des fichiers
//! téléversés, local par défaut ou un seau S3 dont les clés sont des noms
//! de secrets, et les quotas.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"fil\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n";

const SOURCE: &str = "
table posts (id id primary key, photo file);
action publish(photo file) as begin insert into posts (photo) values (:photo); end;
policy publish: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () authenticated render \"home.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(storage: &str) -> SourceSet {
    SourceSet {
        toml: Some(format!("{TOML}[storage]\n{storage}\n")),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("login.html".into(), LOGIN.into()),
            (
                "home.html".into(),
                "<form lingot-action=\"publish\"><input type=\"file\" name=\"photo\"></form>".into(),
            ),
        ],
        ..Default::default()
    }
}

const S3: &str = "backend = \"s3\"\nendpoint = \"https://s3.fr-par.scw.cloud\"\nregion = \"fr-par\"\nbucket = \"my-app-files\"\naccess_key = \"S3_ACCESS\"\nsecret_key = \"S3_SECRET\"";

#[test]
fn a_local_store_and_quotas() {
    let p = check(&app("max_bytes = 1000000\nmax_account_bytes = 5000"))
        .program
        .unwrap();
    assert_eq!(p.config.storage.s3, None);
    assert_eq!(p.config.storage.max_bytes, Some(1_000_000));
    assert_eq!(p.config.storage.max_account_bytes, Some(5000));
    let p = check(&app("backend = \"local\"")).program.unwrap();
    assert_eq!(p.config.storage, Default::default());
    // Une action à fichier peut rendre `quota_exceeded`.
    let a = p.actions.iter().find(|a| a.name == "publish").unwrap();
    assert!(
        a.error_codes.iter().any(|c| c == "quota_exceeded"),
        "{:?}",
        a.error_codes
    );
}

#[test]
fn an_s3_bucket_names_its_secrets() {
    let p = check(&app(&format!("{S3}\nprefix = \"fil/\""))).program.unwrap();
    let s3 = p.config.storage.s3.clone().unwrap();
    assert_eq!(
        (
            s3.https,
            s3.host.as_str(),
            s3.port,
            s3.bucket.as_str(),
            s3.prefix.as_str()
        ),
        (true, "s3.fr-par.scw.cloud", 443, "my-app-files", "fil/")
    );
    assert_eq!(
        (s3.access_key.as_str(), s3.secret_key.as_str()),
        ("S3_ACCESS", "S3_SECRET")
    );
    let names = p.secret_names();
    assert!(
        names.contains(&"S3_ACCESS") && names.contains(&"S3_SECRET"),
        "{names:?}"
    );
    // MinIO local, en clair.
    let local = S3.replace("https://s3.fr-par.scw.cloud", "http://localhost:9100");
    let p = check(&app(&local)).program.unwrap();
    assert_eq!(p.config.storage.s3.unwrap().port, 9100);
}

#[test]
fn a_faulty_storage_section_is_refused_with_a_fix() {
    for bad in [
        "backend = \"ftp\"".to_string(),
        "max_bytes = 0".to_string(),
        "max_account_bytes = \"1GB\"".to_string(),
        // Un seau sans `backend = "s3"`, un `backend = "s3"` incomplet.
        "bucket = \"my-app-files\"".to_string(),
        "backend = \"s3\"\nbucket = \"my-app-files\"".to_string(),
        // La clé elle-même au lieu du nom de son secret.
        S3.replace("\"S3_SECRET\"", "\"wJalrXUtnFEMI/K7MDENG\""),
        S3.replace("https://s3.fr-par.scw.cloud", "http://s3.fr-par.scw.cloud"),
        S3.replace(
            "https://s3.fr-par.scw.cloud",
            "https://s3.fr-par.scw.cloud/my-app-files",
        ),
        S3.replace("my-app-files", "My_Bucket"),
        format!("{S3}\nprefix = \"../x\""),
        format!("{S3}\nprefix = \"/x\""),
        "colour = \"blue\"".to_string(),
    ] {
        let res = check(&app(&bad));
        assert!(res.program.is_none(), "{bad}");
        assert!(
            res.errors
                .iter()
                .all(|e| e.code == "E0130" && !e.fix.is_empty() && !e.message.is_empty() && e.line > 0),
            "{bad}: {:?}",
            res.errors
        );
    }
}

/// Refonte du stockage (10 décembre 2026) : la durée des adresses signées
/// du seau, 60 s par défaut, bornée, et sans objet pour un magasin local.
#[test]
fn a_bucket_sets_the_life_of_its_signed_addresses() {
    let p = check(&app(S3)).program.unwrap();
    assert_eq!(p.config.storage.signed_url_seconds, 60);
    let p = check(&app(&format!("{S3}\nsigned_url_seconds = 300"))).program.unwrap();
    assert_eq!(p.config.storage.signed_url_seconds, 300);
    for bad in [
        format!("{S3}\nsigned_url_seconds = 5"),
        format!("{S3}\nsigned_url_seconds = 604801"),
        format!("{S3}\nsigned_url_seconds = \"60\""),
        // Sans seau, rien n'est signé.
        "signed_url_seconds = 60".to_string(),
    ] {
        let res = check(&app(&bad));
        assert!(res.program.is_none(), "{bad}");
        assert!(
            res.errors
                .iter()
                .all(|e| e.code == "E0130" && !e.fix.is_empty() && e.line > 0),
            "{bad}: {:?}",
            res.errors
        );
    }
}

/// Rapport n° 59, m6 : une valeur qui a la forme d'une clé d'accès (et qui
/// passerait pour un nom de secret : majuscules et chiffres) est refusée,
/// et la correction dit de la révoquer.
#[test]
fn a_key_written_in_place_of_its_secret_name_is_refused() {
    for key in [
        "AKIAIOSFODNN7EXAMPLE",
        "ASIAIOSFODNN7EXAMPLE",
        "SCWABCDEFGHJKMNPQRST",
        "0123456789ABCDEF0123456789ABCDEF",
    ] {
        let res = check(&app(&S3.replace("\"S3_ACCESS\"", &format!("\"{key}\""))));
        assert!(res.program.is_none(), "{key}");
        let e = &res.errors[0];
        assert_eq!(e.code, "E0130", "{key}");
        assert!(e.message.contains("looks like a key itself"), "{}", e.message);
        assert!(
            e.fix.contains("revoke") && e.fix.contains("LINGOT_SECRET_S3_ACCESS"),
            "{}",
            e.fix
        );
        // Le message ne recopie pas la clé.
        assert!(!e.message.contains(key) && !e.fix.contains(key));
    }
    // Un nom de secret ordinaire passe toujours.
    assert!(
        check(&app(&S3.replace("S3_ACCESS", "FILES_KEY_2026")))
            .program
            .is_some()
    );
}

/// Avec un seau, le module d'envoi direct compte dans le JavaScript des
/// pages qui portent un formulaire à fichier, et le rapport d'accès nomme
/// le seau et ce qu'il ouvre.
#[test]
fn the_upload_module_and_the_bucket_are_reported() {
    let uploads = |p: &lingot_check::ir::Program, page: &str| {
        p.page_js
            .iter()
            .any(|j| j.page == page && j.names.iter().any(|n| n == "lingot-upload"))
    };
    let p = check(&app(S3)).program.unwrap();
    assert!(uploads(&p, "/"), "{:?}", p.page_js);
    assert!(!uploads(&p, "/login"));
    let report = lingot_check::report::access_text(&p);
    assert!(
        report.contains("[storage] bucket = \"https://s3.fr-par.scw.cloud/my-app-files, signed addresses valid 60 s\""),
        "{report}"
    );
    // Sans seau : ni module ni ligne.
    let p = check(&app("backend = \"local\"")).program.unwrap();
    assert!(!uploads(&p, "/"));
    assert!(!lingot_check::report::access_text(&p).contains("[storage] bucket"));
}
