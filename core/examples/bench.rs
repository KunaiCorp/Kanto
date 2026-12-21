#![allow(non_snake_case)]
// Mini-bench seul : cargo run -p whisper-soft-core --release --example bench -- <dossier modèles> <modèle>
fn main() {
    let A: Vec<String> = std::env::args().skip(1).collect();
    println!("GPU : {:?}", ws_core::engine::ListGpus());
    let Threads = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4);
    let T0 = std::time::Instant::now();
    let R = ws_core::bench::Run(std::path::Path::new(&A[0]), &A[1], Threads, |L| println!("mesure : {L}…"));
    println!("{R:#?}\ndurée totale {:.1} s", T0.elapsed().as_secs_f64());
}
