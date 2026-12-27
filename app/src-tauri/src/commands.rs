// Commands called by the settings window (invoke)
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use kanto_core::models::{self, ModelStatus};
use kanto_core::{Settings, State};

static DOWNLOADS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsView {
    Dir: String,
    Models: Vec<ModelStatus>,
    Missing: Vec<String>,
    Downloading: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadEvent {
    Key: String,
    Done: u64,
    Total: u64,
    /// progress | done | error | cancelled
    Phase: &'static str,
    Message: Option<String>,
}

#[tauri::command]
pub fn get_settings() -> Settings {
    Settings { LaunchAtLogin: crate::autostart::IsEnabled(), ..crate::CurrentSettings() }
}

/// Effective interface language: "fr" or "en"
#[tauri::command]
pub fn ui_language() -> &'static str {
    kanto_core::i18n::Current().Code()
}

#[tauri::command]
pub fn engine_state() -> State {
    crate::CurrentState()
}

#[tauri::command]
pub fn preview_sound(volume: u32) {
    crate::sound::Play(volume);
}

#[tauri::command(async)]
pub fn list_mics() -> Vec<String> {
    kanto_core::audio::ListMics()
}

#[tauri::command(async)]
pub fn get_models() -> ModelsView {
    let S = crate::CurrentSettings();
    let Dir = S.ModelsDir();
    let Downloading = DOWNLOADS.lock().unwrap().as_ref().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    ModelsView { Dir: Dir.display().to_string(), Models: models::Status(&Dir), Missing: models::Missing(&Dir, &S.Model, S.PartialText), Downloading }
}

/// Saves; reloads the engine only if an engine parameter changed. Returns true if reloaded.
/// `proxy_password`: None = saved password unchanged, Some("") = cleared, Some(x) = new (DPAPI-encrypted)
#[tauri::command]
pub fn save_settings(App: AppHandle, settings: Settings, proxy_password: Option<String>) -> Result<bool, String> {
    let mut New = settings;
    New.Validate();
    let Old = crate::CurrentSettings();
    // the ciphertext never comes from the interface
    New.Proxy.Password = match proxy_password { None => Old.Proxy.Password.clone(), Some(P) => kanto_core::net::Protect(&P)? };
    if New.Proxy.Mode == kanto_core::net::ProxyMode::Manual { kanto_core::net::ParseManual(&New.Proxy.Url).map_err(|e| format!("Proxy: {e}"))?; }
    if New.Shortcut != Old.Shortcut {
        kanto_core::hotkey::SetShortcut(New.Shortcut)?;
    }
    if New.LaunchAtLogin != crate::autostart::IsEnabled() { crate::autostart::Set(New.LaunchAtLogin)?; }
    New.Save()?;
    let Reload = New.EngineKey() != Old.EngineKey() || crate::CurrentState() == State::Error;
    // read at each sentence: applied without reloading the engine
    kanto_core::text::SetVocabulary(New.Vocabulary());
    let Language = New.Language.clone();
    *crate::SETTINGS.lock().unwrap() = Some(New);
    crate::ApplyLanguage(&App, &Language);
    if Reload { crate::Reload(&App); }
    if crate::CurrentSettings().NeedsBench() && std::env::var("KANTO_NO_BENCH").is_err() { crate::StartBench(&App); }
    Ok(Reload)
}

/// `proxy`: proxy settings shown (draft), so downloads work before the first save
#[tauri::command]
pub fn download_model(App: AppHandle, key: String, proxy: Option<kanto_core::net::ProxySettings>, proxy_password: Option<String>) -> Result<(), String> {
    models::Find(&key).ok_or(kanto_core::Tr!("modèle inconnu", "unknown model"))?;
    let Cancel = Arc::new(AtomicBool::new(false));
    {
        let mut G = DOWNLOADS.lock().unwrap();
        let M = G.get_or_insert_with(HashMap::new);
        if M.contains_key(&key) { return Ok(()); }
        M.insert(key.clone(), Cancel.clone());
    }
    let Dir = crate::CurrentSettings().ModelsDir();
    let Proxy = EffectiveProxy(proxy, proxy_password)?;
    std::thread::spawn(move || {
        let Emit = |Done, Total, Phase, Message: Option<String>| {
            let _ = App.emit_to("settings", "download", DownloadEvent { Key: key.clone(), Done, Total, Phase, Message });
        };
        let R = models::Download(&Dir, &key, &Proxy, &Cancel, |D, T| Emit(D, T, "progress", None));
        DOWNLOADS.lock().unwrap().as_mut().map(|m| m.remove(&key));
        match R {
            Ok(()) => {
                Emit(0, 0, "done", None);
                // all required models are there: start the engine without waiting for "Save"
                let S = crate::CurrentSettings();
                if crate::CurrentState() == State::Error && models::Missing(&S.ModelsDir(), &S.Model, S.PartialText).is_empty() {
                    crate::Reload(&App);
                }
            }
            Err(E) if Cancel.load(SeqCst) => { let _ = E; Emit(0, 0, "cancelled", None) }
            Err(E) => Emit(0, 0, "error", Some(E)),
        }
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_download(key: String) {
    if let Some(C) = DOWNLOADS.lock().unwrap().as_ref().and_then(|m| m.get(&key)) { C.store(true, SeqCst); }
}

#[tauri::command(async)]
pub fn delete_model(key: String) -> Result<(), String> {
    let S = crate::CurrentSettings();
    let InUse = key == S.Model || key == models::VAD_KEY || (S.PartialText && key == models::PartialKey(&S.Model));
    if InUse { return Err(kanto_core::Tr!("Ce modèle est utilisé par les réglages actuels.", "This model is used by the current settings.").into()); }
    models::Delete(&S.ModelsDir(), &key)
}

#[tauri::command(async)]
pub fn open_models_dir() -> Result<(), String> {
    let Dir = crate::CurrentSettings().ModelsDir();
    std::fs::create_dir_all(&Dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer.exe").arg(&Dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- network (D27) ----------

/// Tests the draft proxy settings (without saving them); password as in save_settings
#[tauri::command(async)]
pub fn test_proxy(proxy: kanto_core::net::ProxySettings, proxy_password: Option<String>) -> Result<String, String> {
    kanto_core::net::Test(&EffectiveProxy(Some(proxy), proxy_password)?)
}

/// Draft (or saved) proxy settings; password: None = the saved one
fn EffectiveProxy(Proxy: Option<kanto_core::net::ProxySettings>, Password: Option<String>) -> Result<kanto_core::net::ProxySettings, String> {
    let Saved = crate::CurrentSettings().Proxy;
    let mut P = Proxy.unwrap_or_else(|| Saved.clone());
    P.Password = match Password { None => Saved.Password, Some(X) => kanto_core::net::Protect(&X)? };
    Ok(P)
}

/// Summary of the Windows proxy settings ("system" mode)
#[tauri::command(async)]
pub fn system_proxy() -> String {
    kanto_core::net::DescribeSystem()
}

// ---------- updates (D38) ----------

#[tauri::command]
pub fn update_status() -> crate::updates::UpdateView {
    crate::updates::View()
}

/// Immediate check with the proxy settings shown
#[tauri::command(async)]
pub fn check_update(App: AppHandle, proxy: kanto_core::net::ProxySettings, proxy_password: Option<String>) -> Result<crate::updates::UpdateView, String> {
    crate::updates::Check(&App, &EffectiveProxy(Some(proxy), proxy_password)?)
}

#[tauri::command]
pub fn open_release_page() {
    crate::updates::OpenPage();
}

// ---------- HUD (D16) ----------

/// Capsule rectangle within the HUD window (CSS pixels), for dragging and placement
#[tauri::command]
pub fn hud_layout(window: tauri::WebviewWindow, x: f64, y: f64, width: f64, height: f64) {
    let Scale = window.scale_factor().unwrap_or(1.0);
    crate::hud::SetCapsule(x, y, width, height, Scale);
}

#[tauri::command]
pub fn reset_hud_positions() {
    crate::hud::ResetPositions();
}

// ---------- acceleration (D18) ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccelView {
    Gpus: Vec<kanto_core::GpuInfo>,
    Bench: Option<kanto_core::bench::BenchResult>,
    /// the result matches the current model and hardware
    Current: bool,
    Running: bool,
    /// device actually used by the engine: "cpu" or "gpu:<n>"
    Active: String,
}

#[tauri::command(async)]
pub fn get_acceleration() -> AccelView {
    let S = crate::CurrentSettings();
    let Gpus = kanto_core::engine::ListGpus();
    let Bench = kanto_core::bench::Load();
    let Current = Bench.as_ref().map(|b| kanto_core::bench::IsCurrent(b, &S.Model, &Gpus)).unwrap_or(false);
    let Active = S.ResolveGpu().map(|g| format!("gpu:{g}")).unwrap_or("cpu".into());
    AccelView { Gpus, Bench, Current, Running: crate::BENCH_RUNNING.load(SeqCst), Active }
}

#[tauri::command]
pub fn run_bench(App: AppHandle) {
    crate::StartBench(&App);
}
