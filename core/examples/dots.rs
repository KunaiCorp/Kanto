#![allow(non_snake_case)]
// Cherche les sorties « ... » : chaque wav, à plusieurs gains, contexte réduit puis complet
fn main() {
    let A: Vec<String> = std::env::args().skip(1).collect();
    kanto_core::engine::Quiet();
    let E = kanto_core::engine::Engine::Load(&A[0], "small", None).unwrap();
    for W in &A[1..] {
        let mut R = hound::WavReader::open(W).unwrap();
        let S: Vec<f32> = R.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        for Gain in [1.0f32, 0.05, 0.01] {
            let X: Vec<f32> = S.iter().map(|v| v * Gain).collect();
            let T1 = E.TranscribeCtx(&X, 8, None, true, false).unwrap();
            let T2 = E.TranscribeCtx(&X, 8, None, true, true).unwrap();
            println!("{} gain {Gain} {:.1}s | réduit : {:?} | complet : {:?}", W.rsplit('/').next().unwrap(), S.len() as f32 / 16000.0, T1.Text, T2.Text);
        }
    }
}
