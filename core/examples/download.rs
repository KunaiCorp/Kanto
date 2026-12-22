#![allow(non_snake_case)]
// Test manuel du téléchargeur : cargo run -p kanto-core --release --example download -- <dossier> <clé>...
use std::sync::atomic::AtomicBool;

fn main() {
    let A: Vec<String> = std::env::args().skip(1).collect();
    let Dir = std::path::PathBuf::from(&A[0]);
    let Cancel = AtomicBool::new(false);
    for K in &A[1..] {
        let T0 = std::time::Instant::now();
        let mut LastPct = 0;
        let R = kanto_core::models::Download(&Dir, K, &Cancel, |D, T| {
            let P = D * 100 / T.max(1);
            if P >= LastPct + 25 { LastPct = P; println!("  {K} : {P} %"); }
        });
        println!("{K} : {:?} en {:.1} s, installé = {}", R, T0.elapsed().as_secs_f64(), kanto_core::models::IsInstalled(&Dir, K));
    }
    println!("manquants pour small + partiel : {:?}", kanto_core::models::Missing(&Dir, "small", true));
}
