#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]
// Whisper_soft : application zone de notification + HUD + réglages ; le moteur vit dans ws_core
//
// Variables d'environnement de développement :
//   WHISPER_SOFT_MODELS        dossier des modèles (défaut : %LOCALAPPDATA%\Whisper_soft\models)
//   WHISPER_SOFT_FILE          rejoue ce WAV au lieu du micro (tests)
//   WHISPER_SOFT_INSERT_CLASS  n'insère que dans les fenêtres de cette classe (tests)
//   WHISPER_SOFT_AUTOSTART=1   démarre l'écoute dès les modèles chargés
//   WHISPER_SOFT_EXIT_IDLE=1   quitte au retour au repos après une écoute (tests de bout en bout)
//   WHISPER_SOFT_SETTINGS=1    ouvre les réglages au démarrage

mod commands;
mod hud;
mod icon;
mod tray;

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use ws_core::{models, Dictation, Event, Settings, State};

static APP: OnceLock<AppHandle> = OnceLock::new();
static DICTATION: Mutex<Option<Dictation>> = Mutex::new(None);
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static WAS_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_STATE: Mutex<State> = Mutex::new(State::Loading);

pub fn Toggle() {
    if let Some(D) = DICTATION.lock().unwrap().as_ref() { D.Toggle(); return; }
    // moteur absent (modèles manquants) : ouvrir les réglages
    if let Some(A) = APP.get() { OpenSettings(A); }
}

pub fn CurrentSettings() -> Settings {
    SETTINGS.lock().unwrap().clone().unwrap_or_default()
}

pub fn CurrentState() -> State {
    *LAST_STATE.lock().unwrap()
}

pub fn OpenSettings(App: &AppHandle) {
    if let Some(W) = App.get_webview_window("settings") {
        let _ = W.show();
        let _ = W.unminimize();
        let _ = W.set_focus();
    }
}

/// (Re)crée le moteur avec les réglages courants ; sans modèles requis, reste en état d'erreur
pub fn Reload(App: &AppHandle) {
    let S = CurrentSettings();
    let Dir = S.ModelsDir();
    // libère l'ancien moteur (et ses modèles) avant d'en charger un nouveau
    *DICTATION.lock().unwrap() = None;
    let Missing = models::Missing(&Dir, &S.Model, S.PartialText);
    if !Missing.is_empty() {
        let Detail = format!("Modèles à télécharger : {}", Missing.join(", "));
        OnEvent(App, Event::State { State: State::Error, Detail: Some(Detail) });
        return;
    }
    let mut Cfg = S.ToConfig();
    Cfg.FileSource = std::env::var("WHISPER_SOFT_FILE").ok();
    Cfg.InsertClass = std::env::var("WHISPER_SOFT_INSERT_CLASS").ok();
    let H2 = App.clone();
    let Sink: ws_core::Sink = Arc::new(move |E: Event| OnEvent(&H2, E));
    *DICTATION.lock().unwrap() = Some(Dictation::Spawn(Cfg, Sink));
}

fn OnEvent(App: &AppHandle, E: Event) {
    match &E {
        Event::State { State: St, .. } => {
            *LAST_STATE.lock().unwrap() = *St;
            tray::SetState(App, *St);
            hud::OnState(*St);
            if *St == State::Listening { WAS_ACTIVE.store(true, SeqCst); }
            if *St == State::Idle && std::env::var("WHISPER_SOFT_EXIT_IDLE").is_ok() && WAS_ACTIVE.load(SeqCst) {
                let A = App.clone();
                // laisse le temps au dernier texte d'être inséré
                std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(4)); A.exit(0) });
            }
        }
        Event::Final { Text, Method, LatencyMs, .. } => {
            eprintln!("final ({Method:?}, {LatencyMs} ms) : {Text}");
            hud::Poke(1500);
        }
        Event::Error { Message } => { eprintln!("erreur : {Message}"); hud::Poke(5000) }
        _ => {}
    }
    // le HUD reçoit tout ; les réglages seulement l'état (pas le niveau micro, 15 fois par seconde)
    let _ = App.emit_to("hud", "hud", &E);
    if matches!(E, Event::State { .. }) { let _ = App.emit_to("settings", "engine", &E); }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|App, _Argv, _Cwd| OpenSettings(App)))
        .invoke_handler(tauri::generate_handler![
            commands::get_settings, commands::save_settings, commands::get_models, commands::list_mics,
            commands::download_model, commands::cancel_download, commands::delete_model, commands::open_models_dir,
            commands::engine_state,
        ])
        .setup(|App| {
            let Handle = App.handle().clone();
            let _ = APP.set(Handle.clone());
            hud::Init(&Handle)?;
            tray::Init(&Handle)?;
            // la croix des réglages masque la fenêtre (l'application reste dans la zone de notification)
            if let Some(W) = Handle.get_webview_window("settings") {
                let W2 = W.clone();
                W.on_window_event(move |E| if let WindowEvent::CloseRequested { api, .. } = E { api.prevent_close(); let _ = W2.hide(); });
            }

            let mut S = Settings::Load();
            S.Validate();
            let Shortcut = S.Shortcut;
            *SETTINGS.lock().unwrap() = Some(S.clone());

            ws_core::hotkey::Install(Toggle)?;
            if let Err(E) = ws_core::hotkey::SetShortcut(Shortcut) { eprintln!("raccourci : {E}"); }
            Reload(&Handle);
            let FirstRun = !models::Missing(&S.ModelsDir(), &S.Model, S.PartialText).is_empty();
            if FirstRun || std::env::var("WHISPER_SOFT_SETTINGS").is_ok() { OpenSettings(&Handle); }
            if std::env::var("WHISPER_SOFT_AUTOSTART").is_ok() {
                if let Some(D) = DICTATION.lock().unwrap().as_ref() { D.Start(); } // traité dès la fin du chargement
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("démarrage de Whisper_soft");
}
