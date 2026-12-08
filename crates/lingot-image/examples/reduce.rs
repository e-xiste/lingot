//! Mesure : `cargo run --release -p lingot-image --example reduce -- <image> <side> [sortie]`.
//! Affiche le format, les dimensions, la taille produite et la durée.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = std::fs::read(&args[0]).expect("image");
    let side: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1600);
    let t = std::time::Instant::now();
    match lingot_image::reduce(&input, side) {
        Ok(r) => {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            println!(
                "{:?} {}x{} {} bytes in {ms:.1} ms (input {} bytes)",
                r.format,
                r.width,
                r.height,
                r.bytes.len(),
                input.len()
            );
            if let Some(out) = args.get(2) {
                std::fs::write(out, &r.bytes).expect("write");
            }
        }
        Err(e) => println!("refused: {} ({})", e.code(), e.why()),
    }
}
