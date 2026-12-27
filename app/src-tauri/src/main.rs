#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]
// Kanto: notification area application + HUD + settings; the engine lives in kanto_core
//
// Development environment variables:
//   KANTO_MODELS        models folder (default: %LOCALAPPDATA%\Kanto\models)
//   KANTO_FILE          replays this WAV instead of the microphone (tests)
//   KANTO_INSERT_CLASS  inserts only into windows of this class (tests)
//   KANTO_AUTOSTART=1   starts listening as soon as models are loaded
//   KANTO_EXIT_IDLE=1   quits on returning to idle after listening (end-to-end tests)
//   KANTO_SETTINGS=1    opens settings at startup
//   KANTO_NO_BENCH=1    no automatic mini-benchmark (tests)
//   KANTO_VERSION=x.y.z  simulated version for the update check (tests)
//   KANTO_MULTI_INSTANCE=1  allows a 2nd instance (tests alongside the user's instance)

mod commands;
mod hud;
mod icon;
mod sound;
mod tray;
mod autostart;
mod updates;

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use kanto_core::{models, Dictation, Event, Settings, State};

static APP: OnceLock<AppHandle> = OnceLock::new();
static DICTATION: Mutex<Option<Dictation>> = Mutex::new(None);
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static WAS_ACTIVE: AtomicBool = AtomicBool::new(false);
/// listening in progress, so the sound plays only at its start (not at each sentence)
static LISTENING: AtomicBool = AtomicBool::new(false);
static LAST_STATE: Mutex<State> = Mutex::new(State::Loading);
/// last listening activity (start, speech, transcription), for automatic stop
static LAST_ACTIVITY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
pub static BENCH_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct BenchEvent {
    /// running | done
    Phase: &'static str,
    Label: Option<String>,
}

/// CPU / GPU mini-benchmark (D18) in a separate process (`kanto.exe --bench <dir> <model>`):
/// adds no 3rd copy of the model to the app, isolates ggml / Vulkan state from the live engine, and a
/// possible hang does not freeze the app (3 min timeout). Reloads the engine if the choice changes.
pub fn StartBench(App: &AppHandle) {
    if BENCH_RUNNING.swap(true, SeqCst) { return; }
    let S = CurrentSettings();
    if !models::IsInstalled(&S.ModelsDir(), &S.Model) { BENCH_RUNNING.store(false, SeqCst); return; }
    let A = App.clone();
    std::thread::spawn(move || {
        use std::io::BufRead;
        use std::os::windows::process::CommandExt;
        let Before = S.ResolveGpu();
        let Emit = |Phase: &'static str, Label: Option<String>| { let _ = A.emit_to("settings", "bench", BenchEvent { Phase, Label }); };
        // the benchmark loads the whole processor: never during a dictation (seen in real use: 5 to 8 s per sentence).
        // Waits for 10 s without dictation; if a dictation starts during the benchmark, it is killed and rerun later.
        let Dictating = || !matches!(CurrentState(), State::Idle | State::Error | State::Loading);
        let mut Result: Option<kanto_core::bench::BenchResult> = None;
        for _Attempt in 0..20 {
            let mut Quiet = 0;
            while Quiet < 10 { std::thread::sleep(std::time::Duration::from_secs(1)); Quiet = if Dictating() { 0 } else { Quiet + 1 }; }
            let Child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--bench").arg(S.ModelsDir()).arg(&S.Model)
                .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
                .creation_flags(0x0800_0000 | 0x0000_4000) // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
                .spawn();
            let Ok(mut C) = Child else { break };
            let Pid = C.id();
            let Done = std::sync::Arc::new(AtomicBool::new(false));
            let Interrupted = std::sync::Arc::new(AtomicBool::new(false));
            let (D2, I2) = (Done.clone(), Interrupted.clone());
            // watchdog: dictation started → stop the benchmark; benchmark hung → stop after 3 min
            std::thread::spawn(move || {
                for _ in 0..1800 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if D2.load(SeqCst) { return; }
                    if Dictating() { I2.store(true, SeqCst); break; }
                }
                let _ = std::process::Command::new("taskkill").args(["/PID", &Pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000).status();
            });
            for Line in std::io::BufReader::new(C.stdout.take().unwrap()).lines().map_while(Result::ok) {
                if let Some(L) = Line.strip_prefix("progress:") { Emit("running", Some(L.to_string())); }
                else if let Some(J) = Line.strip_prefix("result:") { Result = serde_json::from_str(J).ok(); }
            }
            let _ = C.wait();
            Done.store(true, SeqCst);
            if Interrupted.load(SeqCst) && Result.is_none() {
                eprintln!("mini-bench: interrupted by a dictation, will resume later");
                Emit("running", Some(kanto_core::Tr!("en pause pendant la dictée", "paused while you dictate").into()));
                continue;
            }
            break;
        }
        match &Result {
            Some(R) => {
                eprintln!("mini-bench: {:?} → {}", R.Entries.iter().map(|e| (e.Label.clone(), e.Ms)).collect::<Vec<_>>(), R.Chosen);
                let _ = kanto_core::bench::Save(R);
            }
            None => eprintln!("mini-bench: failed (benchmark process interrupted)"),
        }
        BENCH_RUNNING.store(false, SeqCst);
        Emit("done", None);
        let Now = CurrentSettings();
        if Result.is_some() && Now.Model == S.Model && Now.Acceleration == "auto" && Now.ResolveGpu() != Before { Reload(&A); }
    });
}

/// `--bench <dir> <model>` mode: measures and writes the result to standard output, no interface
fn BenchMode(Args: &[String]) -> ! {
    use std::io::Write;
    let Threads = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4);
    let R = kanto_core::bench::Run(std::path::Path::new(&Args[0]), &Args[1], Threads, |L| {
        println!("progress:{L}");
        let _ = std::io::stdout().flush();
    });
    println!("result:{}", serde_json::to_string(&R).unwrap());
    let _ = std::io::stdout().flush();
    std::process::exit(0)
}

pub fn Toggle() {
    if let Some(D) = DICTATION.lock().unwrap().as_ref() { D.Toggle(); return; }
    // engine absent (missing models): open the settings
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

/// Applies the setting's language (D39): messages, dictation and commands, menu, title, then both windows
pub fn ApplyLanguage(App: &AppHandle, Setting: &str) {
    let L = kanto_core::i18n::Resolve(Setting);
    let Changed = L != kanto_core::i18n::Current();
    kanto_core::i18n::Set(L);
    if let Some(W) = App.get_webview_window("settings") { let _ = W.set_title(kanto_core::Tr!("Kanto : réglages", "Kanto: settings")); }
    if Changed {
        tray::SetLanguage(App);
        let _ = App.emit("lang", L.Code());
    }
}

/// (Re)creates the engine with the current settings; without required models, stays in the error state
pub fn Reload(App: &AppHandle) {
    let S = CurrentSettings();
    let Dir = S.ModelsDir();
    // frees the old engine (and its models) before loading a new one
    *DICTATION.lock().unwrap() = None;
    let Missing = models::Missing(&Dir, &S.Model, S.PartialText);
    if !Missing.is_empty() {
        let Detail = kanto_core::TrF!("Modèles à télécharger : {}", "Models to download: {}", Missing.join(", "));
        OnEvent(App, Event::State { State: State::Error, Detail: Some(Detail) });
        return;
    }
    let mut Cfg = S.ToConfig();
    Cfg.FileSource = std::env::var("KANTO_FILE").ok();
    Cfg.InsertClass = std::env::var("KANTO_INSERT_CLASS").ok();
    let H2 = App.clone();
    let Sink: kanto_core::Sink = Arc::new(move |E: Event| OnEvent(&H2, E));
    *DICTATION.lock().unwrap() = Some(Dictation::Spawn(Cfg, Sink));
}

fn OnEvent(App: &AppHandle, E: Event) {
    match &E {
        Event::State { State: St, .. } => {
            *LAST_STATE.lock().unwrap() = *St;
            *LAST_ACTIVITY.lock().unwrap() = Some(std::time::Instant::now());
            tray::SetState(App, *St);
            hud::OnState(*St);
            match St {
                State::Listening if !LISTENING.swap(true, SeqCst) => {
                    // set before the session reads the microphone (this call comes from its thread)
                    let Volume = CurrentSettings().SoundVolume;
                    kanto_core::dictation::MUTE_MS.store(sound::MuteMs(Volume), SeqCst);
                    sound::Play(Volume);
                }
                // end of listening, reload or failure
                State::Idle | State::Loading | State::Error => LISTENING.store(false, SeqCst),
                _ => {}
            }
            if *St == State::Listening { WAS_ACTIVE.store(true, SeqCst); }
            if *St == State::Idle && std::env::var("KANTO_EXIT_IDLE").is_ok() && WAS_ACTIVE.load(SeqCst) {
                let A = App.clone();
                // leaves time for the last text to be inserted
                std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(4)); A.exit(0) });
            }
        }
        Event::Final { Text, Method, LatencyMs, .. } => {
            eprintln!("final ({Method:?}, {LatencyMs} ms): {Text}");
            hud::Poke(1500);
        }
        Event::Error { Message } => { eprintln!("error: {Message}"); hud::Poke(5000) }
        _ => {}
    }
    // the HUD receives everything; settings only the state (not the mic level, 15 times per second)
    let _ = App.emit_to("hud", "hud", &E);
    if matches!(E, Event::State { .. }) { let _ = App.emit_to("settings", "engine", &E); }
    // live feedback in the settings (level, partial text, inserted sentence): only if the window is visible
    else if matches!(E, Event::Level { .. } | Event::Partial { .. } | Event::Final { .. })
        && App.get_webview_window("settings").and_then(|W| W.is_visible().ok()).unwrap_or(false) {
        let _ = App.emit_to("settings", "live", &E);
    }
}

fn main() {
    let Args: Vec<String> = std::env::args().skip(1).collect();
    if Args.len() == 3 && Args[0] == "--bench" { BenchMode(&Args[1..]); }
    let mut B = tauri::Builder::default();
    // tests: an isolated 2nd instance must be able to run alongside the user's
    if std::env::var("KANTO_MULTI_INSTANCE").is_err() {
        B = B.plugin(tauri_plugin_single_instance::init(|App, _Argv, _Cwd| OpenSettings(App)));
    }
    B
        .invoke_handler(tauri::generate_handler![
            commands::get_settings, commands::ui_language, commands::save_settings, commands::get_models, commands::list_mics,
            commands::download_model, commands::cancel_download, commands::delete_model, commands::open_models_dir,
            commands::engine_state, commands::hud_layout, commands::reset_hud_positions, commands::get_acceleration, commands::run_bench, commands::preview_sound,
            commands::test_proxy, commands::system_proxy, commands::update_status, commands::check_update, commands::open_release_page,
        ])
        .setup(|App| {
            // after the single-instance check: never while another instance is using the folders
            kanto_core::settings::MigrateLegacyDirs();
            let Handle = App.handle().clone();
            let _ = APP.set(Handle.clone());
            let mut S = Settings::Load();
            S.Validate();
            // before creating the menu: its labels follow the language
            kanto_core::i18n::Set(kanto_core::i18n::Resolve(&S.Language));
            hud::Init(&Handle)?;
            tray::Init(&Handle)?;
            ApplyLanguage(&Handle, &S.Language);
            // the settings close button hides the window (the application stays in the notification area)
            if let Some(W) = Handle.get_webview_window("settings") {
                let W2 = W.clone();
                W.on_window_event(move |E| if let WindowEvent::CloseRequested { api, .. } = E { api.prevent_close(); let _ = W2.hide(); });
            }

            let Shortcut = S.Shortcut;
            kanto_core::text::SetVocabulary(S.Vocabulary());
            *SETTINGS.lock().unwrap() = Some(S.clone());

            kanto_core::hotkey::Install(Toggle)?;
            if let Err(E) = kanto_core::hotkey::SetShortcut(Shortcut) { eprintln!("shortcut: {E}"); }
            Reload(&Handle);
            if std::env::var("KANTO_MULTI_INSTANCE").is_err() {
                autostart::RefreshPath();
                updates::Watch(Handle.clone());
            }
            // automatic stop: listening with no speech at all for AutoStopSec seconds (0 = never)
            std::thread::spawn(|| loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Secs = CurrentSettings().AutoStopSec as u64;
                if Secs == 0 || CurrentState() != State::Listening { continue; }
                let Idle = LAST_ACTIVITY.lock().unwrap().map(|T| T.elapsed().as_secs()).unwrap_or(0);
                if Idle >= Secs { eprintln!("automatic stop: {Secs} s without speech"); Toggle(); }
            });
            if S.NeedsBench() && std::env::var("KANTO_NO_BENCH").is_err() {
                // let the engine load first; dictation remains usable during the benchmark
                let H3 = Handle.clone();
                StartBench(&H3);
            }
            let FirstRun = !models::Missing(&S.ModelsDir(), &S.Model, S.PartialText).is_empty();
            if FirstRun || std::env::var("KANTO_SETTINGS").is_ok() { OpenSettings(&Handle); }
            if std::env::var("KANTO_AUTOSTART").is_ok() {
                if let Some(D) = DICTATION.lock().unwrap().as_ref() { D.Start(); } // handled once loading completes
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Kanto startup");
}
