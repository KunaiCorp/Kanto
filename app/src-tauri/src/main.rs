#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]
// Whisper_soft : application zone de notification + HUD ; le moteur vit dans ws_core
//
// Variables d'environnement de développement :
//   WHISPER_SOFT_MODELS        dossier des modèles ggml (défaut : spike/models)
//   WHISPER_SOFT_FILE          rejoue ce WAV au lieu du micro (tests)
//   WHISPER_SOFT_INSERT_CLASS  n'insère que dans les fenêtres de cette classe (tests)
//   WHISPER_SOFT_AUTOSTART=1   démarre l'écoute dès les modèles chargés
//   WHISPER_SOFT_EXIT_IDLE=1   quitte au retour au repos (tests de bout en bout)

mod hud;
mod icon;
mod tray;

use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Emitter};
use ws_core::{Config, Dictation, Event, State};

static DICTATION: OnceLock<Dictation> = OnceLock::new();
static WAS_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn Toggle() {
    if let Some(D) = DICTATION.get() { D.Toggle(); }
}

fn OnEvent(App: &AppHandle, E: Event) {
    match &E {
        Event::State { State: St, .. } => {
            tray::SetState(App, *St);
            hud::OnState(*St);
            if *St == State::Listening { WAS_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst); }
            if *St == State::Idle && std::env::var("WHISPER_SOFT_EXIT_IDLE").is_ok() && WAS_ACTIVE.load(std::sync::atomic::Ordering::SeqCst) {
                let A = App.clone();
                // laisse le temps au dernier texte d'être inséré
                std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(4)); A.exit(0) });
            }
        }
        Event::Final { .. } => hud::Poke(1500),
        Event::Error { Message } => { eprintln!("erreur : {Message}"); hud::Poke(5000) }
        _ => {}
    }
    if let Event::Final { Text, Method, LatencyMs, .. } = &E {
        eprintln!("final ({Method:?}, {LatencyMs} ms) : {Text}");
    }
    let _ = App.emit_to("hud", "hud", &E);
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_App, _Argv, _Cwd| {}))
        .setup(|App| {
            let Handle = App.handle().clone();
            hud::Init(&Handle)?;
            tray::Init(&Handle)?;

            let mut Cfg = Config::default();
            Cfg.FileSource = std::env::var("WHISPER_SOFT_FILE").ok();
            Cfg.InsertClass = std::env::var("WHISPER_SOFT_INSERT_CLASS").ok();
            let H2 = Handle.clone();
            let Sink: ws_core::Sink = Arc::new(move |E: Event| OnEvent(&H2, E));
            let _ = DICTATION.set(Dictation::Spawn(Cfg, Sink));

            ws_core::hotkey::Install(Toggle)?;
            if std::env::var("WHISPER_SOFT_AUTOSTART").is_ok() {
                if let Some(D) = DICTATION.get() { D.Start(); } // traité dès la fin du chargement
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("démarrage de Whisper_soft");
}
