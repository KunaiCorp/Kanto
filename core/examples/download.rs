#![allow(non_snake_case)]
// Test manuel du téléchargeur : cargo run -p kanto-core --release --example download -- <dossier> <clé>... | <dossier> --test
use std::sync::atomic::AtomicBool;

fn main() {
    let A: Vec<String> = std::env::args().skip(1).collect();
    let Dir = std::path::PathBuf::from(&A[0]);
    let Cancel = AtomicBool::new(false);
    // proxy : KANTO_PROXY_MODE (system | none | manual), KANTO_PROXY_URL, KANTO_PROXY_USER, KANTO_PROXY_PASSWORD
    let Var = |K: &str| std::env::var(K).unwrap_or_default();
    let Proxy = kanto_core::net::ProxySettings {
        Mode: serde_json::from_str(&format!("\"{}\"", if Var("KANTO_PROXY_MODE").is_empty() { "system".into() } else { Var("KANTO_PROXY_MODE") })).expect("KANTO_PROXY_MODE"),
        Url: Var("KANTO_PROXY_URL"), User: Var("KANTO_PROXY_USER"),
        Password: kanto_core::net::Protect(&Var("KANTO_PROXY_PASSWORD")).unwrap(),
    };
    if A.get(1).map(|s| s == "--test").unwrap_or(false) { println!("test : {:?}", kanto_core::net::Test(&Proxy)); return; }
    for K in &A[1..] {
        let T0 = std::time::Instant::now();
        let mut LastPct = 0;
        let R = kanto_core::models::Download(&Dir, K, &Proxy, &Cancel, |D, T| {
            let P = D * 100 / T.max(1);
            if P >= LastPct + 25 { LastPct = P; println!("  {K} : {P} %"); }
        });
        println!("{K} : {:?} en {:.1} s, installé = {}", R, T0.elapsed().as_secs_f64(), kanto_core::models::IsInstalled(&Dir, K));
    }
    println!("manquants pour small + partiel : {:?}", kanto_core::models::Missing(&Dir, "small", true));
}
