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
