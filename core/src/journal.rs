// Journal de diagnostic : %LOCALAPPDATA%\Whisper_soft\journal.log (sortie brute de whisper par phrase).
// Reste sur le poste ; remis à zéro au-delà de 1 Mo.
use std::io::Write as _;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

pub fn Path() -> std::path::PathBuf {
    let Base = std::env::var_os("WHISPER_SOFT_JOURNAL").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Whisper_soft").join("journal.log"));
    Base
}

pub fn Write(Line: &str) {
    let _G = LOCK.lock().unwrap();
    let P = Path();
    if let Some(D) = P.parent() { let _ = std::fs::create_dir_all(D); }
    if std::fs::metadata(&P).map(|m| m.len() > 1_000_000).unwrap_or(false) { let _ = std::fs::remove_file(&P); }
    let Now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // heure locale approximative (UTC+1) sans dépendance supplémentaire
    let S = (Now + 3600) % 86_400;
    if let Ok(mut F) = std::fs::OpenOptions::new().create(true).append(true).open(&P) {
        let _ = writeln!(F, "{:02}:{:02}:{:02} {Line}", S / 3600, S / 60 % 60, S % 60);
    }
}
