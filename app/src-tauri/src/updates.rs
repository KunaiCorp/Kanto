// Update notice (D38): daily check on GitHub, shown in the menu and settings.
// Nothing is downloaded or installed: the button opens the release page in the browser.
use kanto_core::{net::ProxySettings, update};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    Current: String,
    /// known newer version, None if up to date or never checked
    Available: Option<String>,
}

/// KANTO_VERSION: simulated version (tests)
fn CurrentVersion() -> String {
    std::env::var("KANTO_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
}

pub fn Available() -> Option<String> {
    AVAILABLE.lock().unwrap().clone()
}

pub fn View() -> UpdateView {
    UpdateView { Current: CurrentVersion(), Available: Available() }
}

pub fn Check(App: &AppHandle, Proxy: &ProxySettings) -> Result<UpdateView, String> {
    let Latest = update::Latest(Proxy)?;
    let Newer = update::IsNewer(&Latest, &CurrentVersion()).then_some(Latest);
    eprintln!("update: {}", Newer.as_deref().unwrap_or("none"));
    *AVAILABLE.lock().unwrap() = Newer.clone();
    crate::tray::SetUpdate(App, Newer.as_deref());
    let V = View();
    let _ = App.emit_to("settings", "update", V.clone());
    Ok(V)
}

pub fn OpenPage() {
    let Url = update::PageUrl(&Available().unwrap_or_else(CurrentVersion));
    if let Err(E) = std::process::Command::new("explorer.exe").arg(Url).spawn() { eprintln!("opening the browser: {E}"); }
}

/// One minute after startup, then once a day (one hour after a failure), if the setting is on
pub fn Watch(App: AppHandle) {
    std::thread::spawn(move || {
        let mut Due = Instant::now() + Duration::from_secs(60);
        loop {
            std::thread::sleep(Duration::from_secs(20));
            let S = crate::CurrentSettings();
            if !S.UpdateCheck || Instant::now() < Due { continue; }
            let Wait = match Check(&App, &S.Proxy) {
                Ok(_) => 24 * 3600,
                Err(E) => { eprintln!("update: {E}"); 3600 }
            };
            Due = Instant::now() + Duration::from_secs(Wait);
        }
    });
}
