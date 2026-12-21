// Fenêtre HUD : jamais activée (WS_EX_NOACTIVATE), absente de la barre des tâches et d'Alt+Tab
// (WS_EX_TOOLWINDOW), traversée par la souris (WS_EX_TRANSPARENT), centrée au-dessus de la barre
// des tâches de l'écran de la fenêtre active (D12, D16 : déplacement et mémoire par écran à venir)
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use ws_core::State;

static HUD: AtomicIsize = AtomicIsize::new(0);
static GEN: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicBool = AtomicBool::new(true);
static VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn Init(App: &AppHandle) -> Result<(), String> {
    let W = App.get_webview_window("hud").ok_or("fenêtre hud absente")?;
    let H = W.hwnd().map_err(|e| e.to_string())?.0 as HWND;
    unsafe {
        let Ex = GetWindowLongPtrW(H, GWL_EXSTYLE);
        SetWindowLongPtrW(H, GWL_EXSTYLE, Ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_TOPMOST) as isize);
    }
    HUD.store(H as isize, SeqCst);
    Ok(())
}

fn Show() {
    let H = HUD.load(SeqCst) as HWND;
    if H.is_null() { return; }
    unsafe {
        // écran de la fenêtre active, zone de travail (hors barre des tâches)
        let Mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let mut Mi: MONITORINFO = std::mem::zeroed();
        Mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(Mon, &mut Mi);
        let mut R: RECT = std::mem::zeroed();
        GetWindowRect(H, &mut R);
        let (Wd, Ht) = (R.right - R.left, R.bottom - R.top);
        let Wk = Mi.rcWork;
        let X = Wk.left + ((Wk.right - Wk.left) - Wd) / 2;
        let Y = Wk.bottom - Ht - 4;
        SetWindowPos(H, HWND_TOPMOST, X, Y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    VISIBLE.store(true, SeqCst);
}

fn Hide() {
    let H = HUD.load(SeqCst) as HWND;
    if !H.is_null() { unsafe { ShowWindow(H, SW_HIDE) }; }
    VISIBLE.store(false, SeqCst);
}

/// Masque après `Ms` si aucun événement plus récent n'est arrivé entre-temps et que l'écoute est coupée
fn HideLater(Ms: u64) {
    let G = GEN.load(SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(Ms));
        if GEN.load(SeqCst) == G && IDLE.load(SeqCst) { Hide(); }
    });
}

pub fn OnState(St: State) {
    GEN.fetch_add(1, SeqCst);
    IDLE.store(matches!(St, State::Idle), SeqCst);
    match St {
        // D13 : rien à l'écran au repos ; on laisse voir « Écoute coupée » un court instant
        State::Idle => { if VISIBLE.load(SeqCst) { HideLater(1200) } }
        _ => Show(),
    }
}

/// Texte inséré ou erreur alors que l'écoute est coupée (dernière phrase après l'arrêt) : affichage bref
pub fn Poke(Ms: u64) {
    GEN.fetch_add(1, SeqCst);
    if IDLE.load(SeqCst) {
        Show();
        HideLater(Ms);
    }
}
