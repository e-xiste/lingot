//! L'hôte face au module de l'exemple (`examples/extension/app/ext/tarifs.wasm`,
//! source dans `examples/extension/app/ext-src/tarifs/`) et face à des modules écrits à la
//! main, octet par octet.

use lingot_ext::{Arg, CallError, ExportError, Limits, LoadError, Module, Ret, Sig, Wire};

fn tarifs() -> Module {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    );
    Module::load(&std::fs::read(path).unwrap()).unwrap()
}

fn quote_sig() -> Sig {
    Sig {
        params: vec![Wire::Int, Wire::Int, Wire::Int, Wire::Bytes],
        ret: Wire::Int,
    }
}

fn stress_sig() -> Sig {
    Sig {
        params: vec![Wire::Int],
        ret: Wire::Int,
    }
}

fn feed_sig() -> Sig {
    Sig {
        params: vec![Wire::Bytes],
        ret: Wire::Bytes,
    }
}

/// Section d'un module : identifiant, taille, contenu.
fn section(id: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![id, body.len() as u8];
    out.extend_from_slice(body);
    out
}

fn module(sections: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"\0asm\x01\0\0\0".to_vec();
    for s in sections {
        out.extend_from_slice(s);
    }
    out
}

#[test]
fn a_declared_function_is_called_with_its_types() {
    let m = tarifs();
    m.check_export("quote", &quote_sig()).unwrap();
    let args = [Arg::Int(10_000), Arg::Int(7), Arg::Int(4), Arg::Bytes(b"high")];
    let (ret, fuel) = m.call("quote", &quote_sig(), &args, &Limits::default()).unwrap();
    assert_eq!(ret, Ret::Int(109_360));
    assert!(fuel > 0 && fuel < 100_000, "{fuel}");
}

#[test]
fn text_goes_in_and_json_comes_out() {
    let m = tarifs();
    m.check_export("parse_feed", &feed_sig()).unwrap();
    let csv = "reference,title,price,season\nP-1,\"Mas, \"\"Le Clos\"\"\",129.90,high\nP-2,Gîte,abc,low\n";
    let (ret, _) = m
        .call(
            "parse_feed",
            &feed_sig(),
            &[Arg::Bytes(csv.as_bytes())],
            &Limits::default(),
        )
        .unwrap();
    assert_eq!(
        ret,
        Ret::Bytes(Some(
            br#"[{"reference":"P-1","title":"Mas, \"Le Clos\"","base_cents":12990,"season":"high"}]"#.to_vec()
        ))
    );
    // Flux illisible : le module rend `null`.
    let (ret, _) = m
        .call("parse_feed", &feed_sig(), &[Arg::Bytes(b"a,b\n")], &Limits::default())
        .unwrap();
    assert_eq!(ret, Ret::Bytes(None));
}

#[test]
fn the_same_call_spends_the_same_fuel() {
    let m = tarifs();
    let args = [Arg::Int(8_000), Arg::Int(3), Arg::Int(2), Arg::Bytes(b"low")];
    let first = m.call("quote", &quote_sig(), &args, &Limits::default()).unwrap();
    for _ in 0..5 {
        assert_eq!(m.call("quote", &quote_sig(), &args, &Limits::default()).unwrap(), first);
    }
    // Un second chargement du même fichier compte pareil.
    assert_eq!(
        tarifs().call("quote", &quote_sig(), &args, &Limits::default()).unwrap(),
        first
    );
}

#[test]
fn an_endless_loop_runs_out_of_fuel() {
    let m = tarifs();
    let limits = Limits {
        fuel: 2_000_000,
        ..Limits::default()
    };
    let err = m.call("stress", &stress_sig(), &[Arg::Int(1)], &limits).unwrap_err();
    assert_eq!(err, CallError::Fuel);
}

#[test]
fn endless_allocation_hits_the_memory_bound() {
    let m = tarifs();
    let limits = Limits {
        memory_bytes: 8 << 20,
        ..Limits::default()
    };
    let err = m.call("stress", &stress_sig(), &[Arg::Int(2)], &limits).unwrap_err();
    assert_eq!(err, CallError::Memory);
}

#[test]
fn a_panic_is_a_trap_and_the_next_call_is_untouched() {
    let m = tarifs();
    let err = m
        .call("stress", &stress_sig(), &[Arg::Int(3)], &Limits::default())
        .unwrap_err();
    assert!(
        matches!(&err, CallError::Trap(t) if t.contains("unreachable")),
        "{err:?}"
    );
    let (ret, _) = m
        .call("stress", &stress_sig(), &[Arg::Int(0)], &Limits::default())
        .unwrap();
    assert_eq!(ret, Ret::Int(0));
}

#[test]
fn a_result_over_the_bound_is_refused() {
    let m = tarifs();
    let limits = Limits {
        result_bytes: 16,
        ..Limits::default()
    };
    let csv = b"reference,title,price,season\nP-1,Mas,129.90,high\n";
    let err = m
        .call("parse_feed", &feed_sig(), &[Arg::Bytes(csv)], &limits)
        .unwrap_err();
    assert_eq!(err, CallError::Memory);
}

#[test]
fn a_missing_or_mistyped_export_is_named() {
    let m = tarifs();
    assert_eq!(
        m.check_export("quota", &quote_sig()),
        Err(ExportError::Missing {
            available: [
                "import_report",
                "listings_csv",
                "parse_feed",
                "quote",
                "read_listings",
                "stress",
                "week_label"
            ]
            .map(String::from)
            .to_vec()
        })
    );
    let wrong = Sig {
        params: vec![Wire::Int, Wire::Int],
        ret: Wire::Bool,
    };
    assert_eq!(
        m.check_export("quote", &wrong),
        Err(ExportError::Mismatch {
            found: "(i64, i64, i64, i32, i32) -> (i64)".into(),
            expected: "(i64, i64) -> (i32)".into(),
        })
    );
}

#[test]
fn a_file_that_is_not_a_module_is_refused() {
    assert!(matches!(Module::load(b"not wasm"), Err(LoadError::Invalid(_))));
    // Un module vide n'exporte pas de mémoire.
    assert_eq!(Module::load(&module(&[])).unwrap_err(), LoadError::NoMemory);
}

#[test]
fn a_module_that_imports_anything_is_refused() {
    // (type (func)) (import "env" "now" (func (type 0)))
    let wasm = module(&[
        section(1, &[1, 0x60, 0, 0]),
        section(2, &[1, 3, b'e', b'n', b'v', 3, b'n', b'o', b'w', 0, 0]),
    ]);
    assert_eq!(
        Module::load(&wasm).unwrap_err(),
        LoadError::Imports(vec!["env.now".into()])
    );
}

#[test]
fn a_start_function_is_refused() {
    // (type (func)) (func (type 0)) (memory 1) (export "memory") (start 0)
    let wasm = module(&[
        section(1, &[1, 0x60, 0, 0]),
        section(3, &[1, 0]),
        section(5, &[1, 0, 1]),
        section(7, &[1, 6, b'm', b'e', b'm', b'o', b'r', b'y', 2, 0]),
        section(8, &[0]),
        section(10, &[1, 2, 0, 0x0b]),
    ]);
    assert_eq!(Module::load(&wasm).unwrap_err(), LoadError::Start);
}

/// Mesure, hors suite : `cargo test -p lingot-ext --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn measure() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap();
    let t = std::time::Instant::now();
    let m = Module::load(&bytes).unwrap();
    println!("load {} bytes: {:?}", bytes.len(), t.elapsed());
    let args = [Arg::Int(10_000), Arg::Int(7), Arg::Int(4), Arg::Bytes(b"high")];
    let n = 200_000;
    let t = std::time::Instant::now();
    let mut fuel = 0;
    for _ in 0..n {
        fuel = m.call("quote", &quote_sig(), &args, &Limits::default()).unwrap().1;
    }
    let d = t.elapsed();
    println!(
        "quote: {:?} per call, {:.0} calls/s, {fuel} fuel",
        d / n,
        n as f64 / d.as_secs_f64()
    );
    // Une instance gardée d'un appel au suivant, sans remise à zéro : la
    // borne haute de ce que l'appel par ligne gagnerait à réutiliser.
    let t = std::time::Instant::now();
    m.call_reusing("quote", &quote_sig(), &args, &Limits::default(), n as usize)
        .unwrap();
    println!("quote, one instance for {n} calls: {:?} per call", t.elapsed() / n);
    let mut csv = String::from("reference,title,price,season\n");
    for i in 0..500 {
        csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
    }
    let n = 2_000;
    let t = std::time::Instant::now();
    let mut out = (0, 0);
    for _ in 0..n {
        let (r, f) = m
            .call(
                "parse_feed",
                &feed_sig(),
                &[Arg::Bytes(csv.as_bytes())],
                &Limits::default(),
            )
            .unwrap();
        if let Ret::Bytes(Some(b)) = r {
            out = (b.len(), f);
        }
    }
    let d = t.elapsed();
    println!(
        "parse_feed 500 lines ({} bytes in, {} out): {:?} per call, {} fuel, {:.0} MB/s",
        csv.len(),
        out.0,
        d / n,
        out.1,
        (csv.len() * n as usize) as f64 / d.as_secs_f64() / 1e6
    );
    for lines in [1, 50, 500, 2000] {
        let mut csv = String::from("reference,title,price,season\n");
        for i in 0..lines {
            csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
        }
        let limits = Limits {
            fuel: u64::MAX / 2,
            memory_bytes: 256 << 20,
            result_bytes: 64 << 20,
        };
        let t = std::time::Instant::now();
        let (_, f) = m
            .call("parse_feed", &feed_sig(), &[Arg::Bytes(csv.as_bytes())], &limits)
            .unwrap();
        println!(
            "parse_feed {lines} lines, {} bytes: {f} fuel, {:?}",
            csv.len(),
            t.elapsed()
        );
    }
    let limits = Limits {
        fuel: 1_000_000_000,
        ..Limits::default()
    };
    let t = std::time::Instant::now();
    let err = m.call("stress", &stress_sig(), &[Arg::Int(1)], &limits).unwrap_err();
    let d = t.elapsed();
    println!("{err:?} after 1e9 fuel: {d:?}, {:.0} M fuel/s", 1e3 / d.as_secs_f64());
}

/// Un module qui réclame plus que la borne dès sa création (1 000 pages,
/// 64 Mio). Refusé à l'appel jusqu'au 11 décembre 2026 ; refusé au
/// chargement depuis (rapport n° 61, m3 : `lingot check` l'admettait et
/// tout appel rendait `too_costly`, sans cause).
#[test]
fn a_memory_larger_than_the_bound_at_instantiation_is_refused() {
    // (type (func (result i64))) (func (type 0) i64.const 0)
    // (memory 1000) (export "memory" (memory 0)) (export "f" (func 0))
    let with_pages = |pages: &[u8]| {
        let mut mem = vec![1, 0];
        mem.extend_from_slice(pages);
        module(&[
            section(1, &[1, 0x60, 0, 1, 0x7e]),
            section(3, &[1, 0]),
            section(5, &mem),
            section(7, &[2, 6, b'm', b'e', b'm', b'o', b'r', b'y', 2, 0, 1, b'f', 0, 0]),
            section(10, &[1, 4, 0, 0x42, 0, 0x0b]),
        ])
    };
    for pages in [&[0xe8, 0x07][..], &[0x81, 0x04]] {
        match Module::load(&with_pages(pages)) {
            Err(LoadError::Bounds(why)) => assert!(why.contains("its memory starts at"), "{why}"),
            other => panic!("{other:?}"),
        }
    }
    // 512 pages, la borne exacte : chargé et appelé.
    let m = Module::load(&with_pages(&[0x80, 0x04])).unwrap();
    let sig = Sig {
        params: vec![],
        ret: Wire::Int,
    };
    assert_eq!(m.call("f", &sig, &[], &Limits::default()).unwrap().0, Ret::Int(0));
}

/// Module `(i64) -> i64` à une mémoire d'une page, avec ces tables et ce
/// corps de fonction.
fn spin_module(tables: &[&[u8]], mem: &[u8], body: &[u8]) -> Vec<u8> {
    let mut sections = vec![section(1, &[1, 0x60, 1, 0x7e, 1, 0x7e]), section(3, &[1, 0])];
    if !tables.is_empty() {
        let mut t = vec![tables.len() as u8];
        for table in tables {
            t.extend_from_slice(table);
        }
        sections.push(section(4, &t));
    }
    sections.push(section(5, mem));
    sections.push(section(
        7,
        &[
            2, 6, b'm', b'e', b'm', b'o', b'r', b'y', 2, 0, 4, b's', b'p', b'i', b'n', 0, 0,
        ],
    ));
    let mut code = vec![1, body.len() as u8];
    code.extend_from_slice(body);
    sections.push(section(10, &code));
    module(&sections)
}

/// Rapport n° 61, M2 : les tables étaient hors de la borne de mémoire. Un
/// module à cent tables de dix millions d'éléments passait `lingot check`,
/// ne dépensait aucun carburant et coûtait 3,9 Go par appel.
#[test]
fn r61_declared_tables_over_the_bounds_are_refused_at_load() {
    let ret0: &[u8] = &[0, 0x42, 0, 0x0b];
    let one_page: &[u8] = &[1, 0, 1];
    // funcref, sans maximum, n éléments.
    let big: &[u8] = &[0x70, 0, 0x80, 0xad, 0xe2, 0x04]; // 10 000 000
    let over: &[u8] = &[0x70, 0, 0x81, 0x80, 0x04]; // 65 537
    let full: &[u8] = &[0x70, 0, 0x80, 0x80, 0x04]; // 65 536
    let tiny: &[u8] = &[0x70, 0, 1];
    for tables in [&[big][..], &[over], &[tiny; 5]] {
        match Module::load(&spin_module(tables, one_page, ret0)) {
            Err(LoadError::Bounds(why)) => assert!(why.contains("4 tables of 65536 elements"), "{why}"),
            other => panic!("{other:?}"),
        }
    }
    // Aux bornes exactes : quatre tables de 65 536 éléments.
    let m = Module::load(&spin_module(&[full; 4], one_page, ret0)).unwrap();
    let (ret, _) = m
        .call("spin", &stress_sig(), &[Arg::Int(0)], &Limits::default())
        .unwrap();
    assert_eq!(ret, Ret::Int(0));
}

/// Rapport n° 61, M2 : `table.grow` en boucle montait à 4 Go en 1,5 s
/// avant d'épuiser le carburant. Une table ne dépasse plus 65 536 éléments.
#[test]
fn r61_a_table_cannot_grow_past_its_bound() {
    // loop { ref.null func ; local.get 0 ; i32.wrap_i64 ; table.grow 0 ; drop ; br 0 }
    let body: &[u8] = &[
        0, 0x03, 0x40, 0xd0, 0x70, 0x20, 0x00, 0xa7, 0xfc, 0x0f, 0x00, 0x1a, 0x0c, 0x00, 0x0b, 0x42, 0x00, 0x0b,
    ];
    let m = Module::load(&spin_module(&[&[0x70, 0, 0]], &[1, 0, 1], body)).unwrap();
    for by in [1_000_000, 1000, 1] {
        let started = std::time::Instant::now();
        let out = m.call("spin", &stress_sig(), &[Arg::Int(by)], &Limits::default());
        assert_eq!(out.unwrap_err(), CallError::Memory, "growing by {by}");
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}

/// Rapport n° 61, M2 : une opération de masse coûtait une unité de
/// carburant pour 64 octets, et un budget durait 413 ms en `memory.copy`.
/// Elle en coûte une pour 8 octets.
#[test]
fn r61_bulk_memory_is_charged_by_volume() {
    // memory.copy(dest 65536, src 0, len 65536) dans une mémoire de 2 pages.
    let body: &[u8] = &[
        0, 0x41, 0x80, 0x80, 0x04, 0x41, 0x00, 0x41, 0x80, 0x80, 0x04, 0xfc, 0x0a, 0x00, 0x00, 0x42, 0x00, 0x0b,
    ];
    let m = Module::load(&spin_module(&[], &[1, 0, 2], body)).unwrap();
    let (ret, fuel) = m
        .call("spin", &stress_sig(), &[Arg::Int(0)], &Limits::default())
        .unwrap();
    assert_eq!(ret, Ret::Int(0));
    let volume = 65_536 / u64::from(lingot_ext::BYTES_PER_FUEL);
    assert!((volume..volume + 64).contains(&fuel), "{fuel}");
    // Sous un budget plus petit que le volume, la copie n'a pas lieu.
    let small = Limits {
        fuel: volume / 2,
        ..Limits::default()
    };
    assert_eq!(
        m.call("spin", &stress_sig(), &[Arg::Int(0)], &small).unwrap_err(),
        CallError::Fuel
    );
}
