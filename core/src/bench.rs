// CPU / GPU mini-bench (D18): a reference sentence transcribed by each device, the fastest wins.
// Tie (difference <= 5 %): the GPU wins, it leaves the CPU free. Result in %APPDATA%\Kanto\bench.json,
// redone if the model or the GPU list changes.
use crate::engine::{self, Engine, GpuInfo};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

const BENCH_WAV: &[u8] = include_bytes!("../assets/bench-fr.wav");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BenchEntry {
    /// "cpu" or "gpu:<n>"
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

/// Hardware fingerprint: GPU list (a card change triggers a new measurement)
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

/// Is the result still valid for this model and hardware?
pub fn IsCurrent(R: &BenchResult, Model: &str, Gpus: &[GpuInfo]) -> bool {
    R.Model == Model && R.Signature == Signature(Gpus)
}

/// "cpu" → None, "gpu:1" → Some(1)
pub fn ParseBackend(B: &str) -> Option<i32> {
    B.strip_prefix("gpu:").and_then(|n| n.parse().ok())
}

fn Measure(Path: &str, Model: &str, Gpu: Option<i32>, Threads: i32, Audio: &[f32]) -> Result<u64, String> {
    let E = Engine::Load(Path, Model, Gpu)?;
    // 1st pass excluded: buffer allocation, Vulkan pipeline compilation
    E.Transcribe(Audio, Threads, None, false).ok_or(crate::Tr!("échec de la transcription", "transcription failed"))?;
    let mut Best = u64::MAX;
    for _ in 0..2 {
        let T0 = Instant::now();
        E.Transcribe(Audio, Threads, None, false).ok_or(crate::Tr!("échec de la transcription", "transcription failed"))?;
        Best = Best.min(T0.elapsed().as_millis() as u64);
    }
    Ok(Best)
}

/// Runs the measurement (a few to a few tens of seconds); `Progress` receives the current device ("cpu", "gpu:<n>")
pub fn Run(ModelsDir: &Path, Model: &str, Threads: i32, mut Progress: impl FnMut(&str)) -> BenchResult {
    engine::Quiet();
    let Gpus = engine::ListGpus();
    let Path = crate::models::FilePath(ModelsDir, Model).to_string_lossy().into_owned();
    let mut R = hound::WavReader::new(std::io::Cursor::new(BENCH_WAV)).expect("reference wav");
    let Audio: Vec<f32> = R.samples::<i16>().map(|s| s.unwrap_or(0) as f32 / 32768.0).collect();
    let AudioMs = (Audio.len() as u64 * 1000) / 16_000;
    let mut Entries = Vec::new();
    let mut Targets: Vec<(String, String, Option<i32>)> = vec![("cpu".into(), crate::TrF!("Processeur ({} threads)", "CPU ({} threads)", Threads), None)];
    for G in &Gpus {
        Targets.push((format!("gpu:{}", G.Index), format!("{}{}", G.Description, if G.Integrated { crate::Tr!(" (intégré)", " (integrated)") } else { "" }), Some(G.Index)));
    }
    for (Backend, Label, Gpu) in Targets {
        Progress(&Backend);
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
            // tie within 5 %: the GPU wins (it frees the CPU)
            if (Ms as f64) <= (BestMs as f64) * 1.05 { Chosen = E.Backend.clone(); BestMs = Ms; }
        }
    }
    BenchResult { Model: Model.into(), Signature: Signature(&Gpus), AudioMs, Entries, Chosen }
}
