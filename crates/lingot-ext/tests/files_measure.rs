//! Mesures, hors suite, des fichiers à la frontière (11 décembre 2026), sur
//! le module de l'exemple :
//! `cargo test -p lingot-ext --release --test files_measure -- --ignored --nocapture`.

use lingot_ext::{Arg, Limits, Module, Ret, Sig, Wire};

fn tarifs() -> (Module, usize) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    );
    let bytes = std::fs::read(path).unwrap();
    (Module::load(&bytes).unwrap(), bytes.len())
}

fn bytes_sig() -> Sig {
    Sig {
        params: vec![Wire::Bytes],
        ret: Wire::Bytes,
    }
}

/// Bornes larges : la mesure dit ce qu'il faut déclarer.
fn wide() -> Limits {
    Limits {
        fuel: 10_000_000_000,
        memory_bytes: 256 << 20,
        result_bytes: 64 << 20,
    }
}

fn csv(lines: usize) -> String {
    let mut csv = String::from("reference;title;price;season\r\n");
    for i in 0..lines {
        csv.push_str(&format!("P-{i};\"Logement; numéro {i}\";{},90;mid\r\n", 50 + i % 400));
    }
    csv
}

fn run(m: &Module, name: &str, arg: &[u8], rounds: u32) -> (Vec<u8>, u64, std::time::Duration) {
    let t = std::time::Instant::now();
    let mut out = (Vec::new(), 0);
    for _ in 0..rounds {
        let (ret, fuel) = m.call(name, &bytes_sig(), &[Arg::Bytes(arg)], &wide()).unwrap();
        let Ret::Bytes(Some(b)) = ret else {
            panic!("{name}: null")
        };
        out = (b, fuel);
    }
    (out.0, out.1, t.elapsed() / rounds)
}

#[test]
#[ignore]
fn measure() {
    let (m, size) = tarifs();
    println!("module: {size} bytes");
    for lines in [100usize, 1_000, 10_000] {
        let doc = csv(lines);
        let rounds = (20_000 / lines as u32).max(3);
        let (json, fuel, d) = run(&m, "read_listings", doc.as_bytes(), rounds);
        println!(
            "read_listings {lines} lines ({} bytes in, {} bytes of JSON out): {d:?} per call, {fuel} fuel",
            doc.len(),
            json.len()
        );
        let (report, fuel, d) = run(&m, "import_report", doc.as_bytes(), rounds);
        println!(
            "import_report {lines} lines ({} bytes out): {d:?} per call, {fuel} fuel",
            report.len()
        );
        // Le document d'une route `download ... through` : la réponse de
        // la vue.
        let mut rows = String::from("{\"rows\":[");
        for i in 0..lines {
            if i > 0 {
                rows.push(',');
            }
            rows.push_str(&format!(
                "{{\"id\":{i},\"reference\":\"P-{i}\",\"title\":\"Logement; numéro {i}\",\"base_cents\":{},\"season\":\"mid\"}}",
                5_090 + i
            ));
        }
        rows.push_str("]}");
        let (file, fuel, d) = run(&m, "listings_csv", rows.as_bytes(), rounds);
        println!(
            "listings_csv {lines} rows ({} bytes of JSON in, {} bytes out): {d:?} per call, {fuel} fuel",
            rows.len(),
            file.len()
        );
    }
    // Le coût fixe d'un appel : ce qu'un appel par ligne d'une vue
    // paierait à chaque ligne.
    let quote = Sig {
        params: vec![Wire::Int, Wire::Int, Wire::Int, Wire::Bytes],
        ret: Wire::Int,
    };
    let args = [Arg::Int(10_000), Arg::Int(7), Arg::Int(4), Arg::Bytes(b"high")];
    let n = 100_000u32;
    let t = std::time::Instant::now();
    let mut fuel = 0;
    for _ in 0..n {
        fuel = m.call("quote", &quote, &args, &Limits::default()).unwrap().1;
    }
    println!("quote: {:?} per call, {fuel} fuel", t.elapsed() / n);
}
