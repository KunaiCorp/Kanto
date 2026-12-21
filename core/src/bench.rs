// Mini-bench CPU / GPU (D18) : une phrase de référence transcrite par chaque périphérique, le plus rapide gagne.
// Égalité (écart <= 5 %) : le GPU l'emporte, il laisse le processeur libre. Résultat dans %APPDATA%\Whisper_soft\bench.json,
// refait si le modèle ou la liste des GPU change.
use crate::engine::{self, Engine, GpuInfo};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

const BENCH_WAV: &[u8] = include_bytes!("../assets/bench-fr.wav");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BenchEntry {
    /// "cpu" ou "gpu:<n>"
    pub Backend: String,
    pub Label: String,
    pub Ms: Option<u64>,
    pub Error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BenchResult {
    pub Model: String,
    pub Signature: String,
    pub AudioMs: u64,
    pub Entries: Vec<BenchEntry>,
    pub Chosen: String,
}

pub fn Path() -> PathBuf {
    crate::settings::ConfigPath().with_file_name("bench.json")
}

/// Empreinte du matériel : liste des GPU (un changement de carte relance la mesure)
pub fn Signature(Gpus: &[GpuInfo]) -> String {
    let Cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    let G: Vec<String> = Gpus.iter().map(|g| g.Description.clone()).collect();
    format!("cpu{Cpus}|{}", G.join("|"))
}

pub fn Load() -> Option<BenchResult> {
    std::fs::read_to_string(Path()).ok().and_then(|s| serde_json::from_str(&s).ok())
}

pub fn Save(R: &BenchResult) -> Result<(), String> {
    let P = Path();
    std::fs::create_dir_all(P.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&P, serde_json::to_string_pretty(R).unwrap()).map_err(|e| e.to_string())
}

/// Résultat encore valable pour ce modèle et ce matériel ?
pub fn IsCurrent(R: &BenchResult, Model: &str, Gpus: &[GpuInfo]) -> bool {
    R.Model == Model && R.Signature == Signature(Gpus)
}

/// "cpu" → None, "gpu:1" → Some(1)
pub fn ParseBackend(B: &str) -> Option<i32> {
    B.strip_prefix("gpu:").and_then(|n| n.parse().ok())
}

fn Measure(Path: &str, Model: &str, Gpu: Option<i32>, Threads: i32, Audio: &[f32]) -> Result<u64, String> {
    let E = Engine::Load(Path, Model, Gpu)?;
    // 1re passe exclue : allocation des tampons, compilation des pipelines Vulkan
    E.Transcribe(Audio, Threads, None, false).ok_or("échec de la transcription")?;
    let mut Best = u64::MAX;
    for _ in 0..2 {
        let T0 = Instant::now();
        E.Transcribe(Audio, Threads, None, false).ok_or("échec de la transcription")?;
        Best = Best.min(T0.elapsed().as_millis() as u64);
    }
    Ok(Best)
}

/// Lance la mesure (plusieurs secondes à quelques dizaines de secondes) ; `Progress` reçoit le libellé en cours
pub fn Run(ModelsDir: &Path, Model: &str, Threads: i32, mut Progress: impl FnMut(&str)) -> BenchResult {
    engine::Quiet();
    let Gpus = engine::ListGpus();
    let Path = crate::models::FilePath(ModelsDir, Model).to_string_lossy().into_owned();
    let mut R = hound::WavReader::new(std::io::Cursor::new(BENCH_WAV)).expect("wav de référence");
    let Audio: Vec<f32> = R.samples::<i16>().map(|s| s.unwrap_or(0) as f32 / 32768.0).collect();
    let AudioMs = (Audio.len() as u64 * 1000) / 16_000;
    let mut Entries = Vec::new();
    let mut Targets: Vec<(String, String, Option<i32>)> = vec![("cpu".into(), format!("Processeur ({Threads} threads)"), None)];
    for G in &Gpus {
        Targets.push((format!("gpu:{}", G.Index), format!("{}{}", G.Description, if G.Integrated { " (intégré)" } else { "" }), Some(G.Index)));
    }
    for (Backend, Label, Gpu) in Targets {
        Progress(&Label);
        let (Ms, Error) = match Measure(&Path, Model, Gpu, Threads, &Audio) {
            Ok(Ms) => (Some(Ms), None),
            Err(E) => (None, Some(E)),
        };
        Entries.push(BenchEntry { Backend, Label, Ms, Error });
    }
    let Cpu = Entries[0].Ms.unwrap_or(u64::MAX);
    let mut Chosen = "cpu".to_string();
    let mut BestMs = Cpu;
    for E in &Entries[1..] {
        if let Some(Ms) = E.Ms {
            // égalité à 5 % près : le GPU l'emporte (il libère le processeur)
            if (Ms as f64) <= (BestMs as f64) * 1.05 { Chosen = E.Backend.clone(); BestMs = Ms; }
        }
    }
    BenchResult { Model: Model.into(), Signature: Signature(&Gpus), AudioMs, Entries, Chosen }
}
