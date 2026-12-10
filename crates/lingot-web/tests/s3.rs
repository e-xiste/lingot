//! Le magasin S3 contre un vrai serveur compatible (MinIO local), jamais un
//! compte de nuage. L'essai ne tourne que si `LINGOT_TEST_S3` vaut
//! `http://localhost:<port>` ; les clés sont `lingottest` /
//! `lingottestsecret` :
//!
//! ```text
//! docker run -d --rm -p 127.0.0.1:9100:9000 -e MINIO_ROOT_USER=lingottest \
//!   -e MINIO_ROOT_PASSWORD=lingottestsecret cgr.dev/chainguard/minio server /data
//! LINGOT_TEST_S3=http://localhost:9100 cargo test -p lingot-web --test s3
//! ```

use lingot_check::ir::S3Config;
use lingot_store::objects::{ObjectStore, Spool, sha256};
use lingot_web::s3::S3Objects;
use std::io::Read;

fn bucket() -> Option<S3Objects> {
    let endpoint = std::env::var("LINGOT_TEST_S3").ok()?;
    let port = endpoint.rsplit(':').next()?.trim_end_matches('/').parse().ok()?;
    let spool = std::env::temp_dir().join(format!("lingot-s3-spool-{}", std::process::id()));
    let s3 = S3Objects::new(
        S3Config {
            endpoint: endpoint.clone(),
            https: false,
            host: "localhost".into(),
            port,
            region: "us-east-1".into(),
            bucket: "lingot-test".into(),
            prefix: format!("run-{}/", std::process::id()),
            access_key: "S3_ACCESS".into(),
            secret_key: "S3_SECRET".into(),
        },
        "lingottest".into(),
        "lingottestsecret".into(),
        spool,
    );
    s3.create_bucket().unwrap();
    Some(s3)
}

#[test]
fn objects_round_trip_through_an_s3_bucket() {
    let Some(s3) = bucket() else {
        eprintln!("LINGOT_TEST_S3 is not set: S3 test skipped");
        return;
    };
    // Petit objet, en mémoire.
    let small = b"hello object store".to_vec();
    let a = sha256(&small);
    assert_eq!(s3.size(&a).unwrap(), None);
    s3.put_bytes(&a, &small).unwrap();
    s3.put_bytes(&a, &small).unwrap();
    assert_eq!(s3.size(&a).unwrap(), Some(small.len() as u64));
    let mut got = Vec::new();
    s3.read(&a, 6, 6).unwrap().read_to_end(&mut got).unwrap();
    assert_eq!(got, b"object");

    // Gros objet, depuis un fichier d'attente : envoyé en flux.
    std::fs::create_dir_all(s3.spool_dir()).unwrap();
    let big: Vec<u8> = (0..12_000_000u32).map(|i| (i % 251) as u8).collect();
    let mut sp = Spool::create(s3.spool_dir(), 1 << 30).unwrap();
    for c in big.chunks(1 << 20) {
        sp.write(c).unwrap();
    }
    let done = sp.finish().unwrap();
    assert_eq!(done.sha, sha256(&big));
    done.place(&s3).unwrap();
    let mut all = Vec::new();
    s3.read(&done.sha, 0, big.len() as u64)
        .unwrap()
        .read_to_end(&mut all)
        .unwrap();
    assert!(all == big);

    // Liste, puis retrait.
    let mut listed = Vec::new();
    s3.list(&mut |sha, at| {
        listed.push((sha, at));
        true
    })
    .unwrap();
    listed.sort();
    let mut want = vec![a, done.sha];
    want.sort();
    assert_eq!(listed.iter().map(|l| l.0).collect::<Vec<_>>(), want);
    assert!(listed.iter().all(|l| l.1 > 0));
    for sha in want {
        s3.delete(&sha).unwrap();
        assert_eq!(s3.size(&sha).unwrap(), None);
    }
    let _ = std::fs::remove_dir_all(s3.spool_dir());
    // Une mauvaise clé secrète : la signature est refusée par le serveur.
    let endpoint = std::env::var("LINGOT_TEST_S3").unwrap();
    let port = endpoint
        .rsplit(':')
        .next()
        .unwrap()
        .trim_end_matches('/')
        .parse()
        .unwrap();
    let wrong = S3Objects::new(
        S3Config {
            endpoint,
            https: false,
            host: "localhost".into(),
            port,
            region: "us-east-1".into(),
            bucket: "lingot-test".into(),
            prefix: String::new(),
            access_key: "S3_ACCESS".into(),
            secret_key: "S3_SECRET".into(),
        },
        "lingottest".into(),
        "not-the-secret".into(),
        std::env::temp_dir(),
    );
    let e = wrong.size(&a).unwrap_err().to_string();
    assert!(e.contains("403"), "{e}");
}
