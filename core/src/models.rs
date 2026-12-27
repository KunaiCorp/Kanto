// Model catalog, install state and verified download (SHA-256)
// Source: Hugging Face (ggerganov/whisper.cpp, ggml-org/whisper-vad, ggml-org/parakeet-GGUF); checksums recorded on 2026-12-21
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub struct ModelInfo {
    pub Key: &'static str,
    pub Label: &'static str,
    pub Note: &'static str,
    pub LabelEn: &'static str,
    pub NoteEn: &'static str,
    pub Url: &'static str,
    pub Size: u64,
    pub Sha256: &'static str,
    /// offered as the main model
    pub Selectable: bool,
}

pub const VAD_KEY: &str = "silero-v5.1.2";
pub const PARTIAL_KEY: &str = "base";
pub const DEFAULT_KEY: &str = "parakeet-tdt-0.6b-v3-q8_0";

/// Partial text model: Parakeet is fast enough to handle it, Whisper models delegate to Base
pub fn PartialKey(Model: &str) -> &str {
    if Model.starts_with("parakeet") { Model } else { PARTIAL_KEY }
}

pub const CATALOG: &[ModelInfo] = &[
    ModelInfo { Key: "silero-v5.1.2", Label: "Détection de la parole (Silero)", Note: "Requis", LabelEn: "Speech detection (Silero)", NoteEn: "Required", Size: 885_098,
        Url: "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin",
        Sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf", Selectable: false },
    ModelInfo { Key: "parakeet-tdt-0.6b-v3-q8_0", Label: "Parakeet v3", Note: "Précis et rapide sur processeur. Langue détectée automatiquement.", LabelEn: "Parakeet v3", NoteEn: "Accurate and fast on the CPU. Language detected automatically.", Size: 668_757_119,
        Url: "https://huggingface.co/ggml-org/parakeet-GGUF/resolve/main/ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
        Sha256: "4d64e9e96c2792186d072fde0034df0ad670cf680a2f53069052ead827fd600e", Selectable: true },
    ModelInfo { Key: "base", Label: "Base", Note: "Rapide, plus d'erreurs. Sert aussi au texte en cours de dictée avec les modèles Whisper.", LabelEn: "Base", NoteEn: "Fast, more mistakes. Also used for live text with Whisper models.", Size: 147_951_465,
        Url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        Sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe", Selectable: true },
    ModelInfo { Key: "small", Label: "Small", Note: "Modèle Whisper équilibré, dans la langue de l'application.", LabelEn: "Small", NoteEn: "Balanced Whisper model, transcribes in the app language.", Size: 487_601_967,
        Url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        Sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b", Selectable: true },
    ModelInfo { Key: "large-v3-turbo-q8_0", Label: "Large v3 Turbo", Note: "Le plus précis ; lent sans carte graphique dédiée.", LabelEn: "Large v3 Turbo", NoteEn: "Most accurate; slow without a dedicated graphics card.", Size: 874_188_075,
        Url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin",
        Sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1", Selectable: true },
];

pub fn Find(Key: &str) -> Option<&'static ModelInfo> {
    CATALOG.iter().find(|m| m.Key == Key)
}

pub fn FilePath(Dir: &Path, Key: &str) -> PathBuf {
    Dir.join(format!("ggml-{Key}.bin"))
}

/// Installed = file present with the expected size (the checksum is verified at download)
pub fn IsInstalled(Dir: &Path, Key: &str) -> bool {
    match (Find(Key), fs::metadata(FilePath(Dir, Key))) {
        (Some(M), Ok(Md)) => Md.len() == M.Size,
        (None, Ok(_)) => true,
        _ => false,
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub Key: String,
    pub Label: String,
    pub Note: String,
    pub Size: u64,
    pub Installed: bool,
    pub Selectable: bool,
}

pub fn Status(Dir: &Path) -> Vec<ModelStatus> {
    CATALOG.iter().map(|m| ModelStatus {
        Key: m.Key.into(), Label: crate::i18n::Current().Pick(m.Label, m.LabelEn).into(), Note: crate::i18n::Current().Pick(m.Note, m.NoteEn).into(), Size: m.Size,
        Installed: IsInstalled(Dir, m.Key), Selectable: m.Selectable,
    }).collect()
}

/// Models required by a configuration and missing from the folder
pub fn Missing(Dir: &Path, Model: &str, Partial: bool) -> Vec<String> {
    let mut Need = vec![VAD_KEY, Model];
    if Partial && PartialKey(Model) != Model { Need.push(PartialKey(Model)); }
    Need.into_iter().filter(|k| !IsInstalled(Dir, k)).map(String::from).collect()
}

fn Hex(B: &[u8]) -> String {
    B.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads into `<file>.part`, checks size and SHA-256, then renames. `Progress(done, total)`.
pub fn Download(Dir: &Path, Key: &str, Proxy: &crate::net::ProxySettings, Cancel: &AtomicBool, mut Progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let M = Find(Key).ok_or_else(|| crate::TrF!("modèle inconnu : {}", "unknown model: {}", Key))?;
    fs::create_dir_all(Dir).map_err(|e| format!("{}: {e}", Dir.display()))?;
    let Final = FilePath(Dir, Key);
    let Part = Final.with_extension("bin.part");
    // WinHTTP + proxy from the settings (D27); 60 s without data = failure
    let Resp = crate::net::Get(M.Url, Proxy, Duration::from_secs(60)).map_err(|e| crate::TrF!("téléchargement : {}", "download: {}", e))?;
    if Resp.Status != 200 { return Err(crate::TrF!("téléchargement : réponse HTTP {}", "download: HTTP response {}", Resp.Status)); }
    let mut Reader = Resp.take(M.Size + 1024);
    let mut F = fs::File::create(&Part).map_err(|e| e.to_string())?;
    let mut H = Sha256::new();
    let mut Buf = vec![0u8; 1 << 16];
    let (mut Done, mut Last) = (0u64, Instant::now());
    let Res = (|| -> Result<(), String> {
        loop {
            if Cancel.load(Ordering::SeqCst) { return Err(crate::Tr!("annulé", "cancelled").into()); }
            let N = Reader.read(&mut Buf).map_err(|e| crate::TrF!("lecture : {}", "read: {}", e))?;
            if N == 0 { break; }
            F.write_all(&Buf[..N]).map_err(|e| crate::TrF!("écriture : {}", "write: {}", e))?;
            H.update(&Buf[..N]);
            Done += N as u64;
            if Last.elapsed() > Duration::from_millis(150) { Progress(Done, M.Size); Last = Instant::now(); }
        }
        F.flush().map_err(|e| e.to_string())?;
        if Done != M.Size { return Err(crate::TrF!("taille reçue {} au lieu de {}", "received size {} instead of {}", Done, M.Size)); }
        let Got = Hex(&H.finalize());
        if Got != M.Sha256 { return Err(crate::TrF!("empreinte SHA-256 invalide ({})", "invalid SHA-256 checksum ({})", Got)); }
        Ok(())
    })();
    drop(F);
    match Res {
        Ok(()) => {
            fs::rename(&Part, &Final).map_err(|e| e.to_string())?;
            Progress(M.Size, M.Size);
            Ok(())
        }
        Err(E) => { let _ = fs::remove_file(&Part); Err(E) }
    }
}

pub fn Delete(Dir: &Path, Key: &str) -> Result<(), String> {
    fs::remove_file(FilePath(Dir, Key)).map_err(|e| e.to_string())
}
