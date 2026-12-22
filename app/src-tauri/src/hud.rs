// Fenêtre HUD : jamais activée (WS_EX_NOACTIVATE), absente de la barre des tâches et d'Alt+Tab
// (WS_EX_TOOLWINDOW), traversée par la souris (WS_EX_TRANSPARENT), sur l'écran de la fenêtre active.
// D16 : déplacement par glisser via un hook souris bas niveau (la fenêtre ne reçoit jamais le clic, donc ne
// prend jamais le focus et le clic n'atteint pas l'application dessous) ; position mémorisée par écran.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use kanto_core::State;

static HUD: AtomicIsize = AtomicIsize::new(0);
static GEN: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicBool = AtomicBool::new(true);
static VISIBLE: AtomicBool = AtomicBool::new(false);
static DRAGGING: AtomicBool = AtomicBool::new(false);
// rectangle de la capsule dans la fenêtre, en pixels physiques (rapporté par le HUD)
static CAP: [AtomicI32; 4] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];
// décalage curseur → coin de la fenêtre pendant le glisser
static GRAB: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];
static POSITIONS: Mutex<Option<HashMap<String, Offset>>> = Mutex::new(None);

/// Position de la fenêtre relative au coin haut gauche de la zone de travail de l'écran
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
struct Offset {
    X: i32,
    Y: i32,
}

fn PositionsPath() -> std::path::PathBuf {
    kanto_core::settings::ConfigPath().with_file_name("hud.json")
}

fn Hwnd() -> HWND {
    HUD.load(SeqCst) as HWND
}

pub fn Init(App: &AppHandle) -> Result<(), String> {
    let W = App.get_webview_window("hud").ok_or("fenêtre hud absente")?;
    let H = W.hwnd().map_err(|e| e.to_string())?.0 as HWND;
    unsafe {
        let Ex = GetWindowLongPtrW(H, GWL_EXSTYLE);
        SetWindowLongPtrW(H, GWL_EXSTYLE, Ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_TOPMOST) as isize);
    }
    HUD.store(H as isize, SeqCst);
    let Saved: HashMap<String, Offset> = std::fs::read_to_string(PositionsPath()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    *POSITIONS.lock().unwrap() = Some(Saved);
    StartMouseHook();
    Ok(())
}

/// Le HUD rapporte le rectangle de sa capsule (pixels CSS) ; conversion en pixels physiques
pub fn SetCapsule(X: f64, Y: f64, W: f64, H: f64, Scale: f64) {
    for (I, V) in [X, Y, W, H].iter().enumerate() { CAP[I].store((V * Scale).round() as i32, SeqCst); }
}

struct Monitor {
    Key: String,
    Work: RECT,
}

fn MonitorInfo(M: HMONITOR) -> Monitor {
    unsafe {
        let mut Mi: MONITORINFOEXW = std::mem::zeroed();
        Mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(M, &mut Mi as *mut MONITORINFOEXW as *mut MONITORINFO);
        let N = Mi.szDevice.iter().position(|c| *c == 0).unwrap_or(Mi.szDevice.len());
        let R = Mi.monitorInfo.rcMonitor;
        // nom du périphérique + résolution : une autre résolution = une autre position
        let Key = format!("{}|{}x{}", String::from_utf16_lossy(&Mi.szDevice[..N]), R.right - R.left, R.bottom - R.top);
        Monitor { Key, Work: Mi.monitorInfo.rcWork }
    }
}

fn WindowSize(H: HWND) -> (i32, i32) {
    let mut R: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(H, &mut R) };
    (R.right - R.left, R.bottom - R.top)
}

/// Garde la capsule entièrement dans la zone de travail
fn Clamp(X: i32, Y: i32, Wk: &RECT) -> (i32, i32) {
    let (Cx, Cy, Cw, Ch) = (CAP[0].load(SeqCst), CAP[1].load(SeqCst), CAP[2].load(SeqCst).max(1), CAP[3].load(SeqCst).max(1));
    let X = X.clamp(Wk.left - Cx, (Wk.right - Cx - Cw).max(Wk.left - Cx));
    let Y = Y.clamp(Wk.top - Cy, (Wk.bottom - Cy - Ch).max(Wk.top - Cy));
    (X, Y)
}

fn Show() {
    let H = Hwnd();
    if H.is_null() { return; }
    if DRAGGING.load(SeqCst) { VISIBLE.store(true, SeqCst); return; }
    unsafe {
        let M = MonitorInfo(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST));
        let (Wd, Ht) = WindowSize(H);
        let Wk = M.Work;
        let Saved = POSITIONS.lock().unwrap().as_ref().and_then(|p| p.get(&M.Key).copied());
        let (X, Y) = match Saved {
            Some(O) => Clamp(Wk.left + O.X, Wk.top + O.Y, &Wk),
            None => (Wk.left + ((Wk.right - Wk.left) - Wd) / 2, Wk.bottom - Ht - 4),
        };
        SetWindowPos(H, HWND_TOPMOST, X, Y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    VISIBLE.store(true, SeqCst);
}

fn Hide() {
    let H = Hwnd();
    if !H.is_null() && !DRAGGING.load(SeqCst) { unsafe { ShowWindow(H, SW_HIDE) }; VISIBLE.store(false, SeqCst); }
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

/// Oublie toutes les positions mémorisées (bouton des réglages)
pub fn ResetPositions() {
    *POSITIONS.lock().unwrap() = Some(HashMap::new());
    let _ = std::fs::remove_file(PositionsPath());
    if VISIBLE.load(SeqCst) { Show(); }
}

// ---------- glisser (hook souris bas niveau) ----------

fn InCapsule(P: POINT) -> bool {
    let H = Hwnd();
    if H.is_null() || !VISIBLE.load(SeqCst) { return false; }
    let mut R: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(H, &mut R) };
    let (Cx, Cy, Cw, Ch) = (CAP[0].load(SeqCst), CAP[1].load(SeqCst), CAP[2].load(SeqCst), CAP[3].load(SeqCst));
    Cw > 0 && P.x >= R.left + Cx && P.x < R.left + Cx + Cw && P.y >= R.top + Cy && P.y < R.top + Cy + Ch
}

fn SaveDropPosition() {
    let H = Hwnd();
    let mut R: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(H, &mut R) };
    // écran sous le centre de la capsule
    let C = POINT { x: R.left + CAP[0].load(SeqCst) + CAP[2].load(SeqCst) / 2, y: R.top + CAP[1].load(SeqCst) + CAP[3].load(SeqCst) / 2 };
    let M = MonitorInfo(unsafe { MonitorFromPoint(C, MONITOR_DEFAULTTONEAREST) });
    let (X, Y) = Clamp(R.left, R.top, &M.Work);
    if (X, Y) != (R.left, R.top) {
        unsafe { SetWindowPos(H, HWND_TOPMOST, X, Y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
    let Map = {
        let mut G = POSITIONS.lock().unwrap();
        let P = G.get_or_insert_with(HashMap::new);
        P.insert(M.Key, Offset { X: X - M.Work.left, Y: Y - M.Work.top });
        P.clone()
    };
    // écriture hors du thread du hook (il doit répondre en quelques millisecondes)
    std::thread::spawn(move || {
        let Path = PositionsPath();
        let _ = std::fs::create_dir_all(Path.parent().unwrap());
        let _ = std::fs::write(Path, serde_json::to_string_pretty(&Map).unwrap_or_default());
    });
}

unsafe extern "system" fn MouseProc(Code: i32, WParam: WPARAM, LParam: LPARAM) -> LRESULT {
    if Code == HC_ACTION as i32 {
        let M = &*(LParam as *const MSLLHOOKSTRUCT);
        match WParam as u32 {
            WM_LBUTTONDOWN if InCapsule(M.pt) => {
                let mut R: RECT = std::mem::zeroed();
                GetWindowRect(Hwnd(), &mut R);
                GRAB[0].store(M.pt.x - R.left, SeqCst);
                GRAB[1].store(M.pt.y - R.top, SeqCst);
                DRAGGING.store(true, SeqCst);
                return 1; // le clic n'atteint pas la fenêtre dessous
            }
            WM_MOUSEMOVE if DRAGGING.load(SeqCst) => {
                // SWP_ASYNCWINDOWPOS : ne bloque pas le hook si le thread de la fenêtre est occupé
                SetWindowPos(Hwnd(), HWND_TOPMOST, M.pt.x - GRAB[0].load(SeqCst), M.pt.y - GRAB[1].load(SeqCst), 0, 0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
            WM_LBUTTONUP if DRAGGING.load(SeqCst) => {
                DRAGGING.store(false, SeqCst);
                SaveDropPosition();
                return 1;
            }
            _ => {}
        }
    }
    CallNextHookEx(null_mut(), Code, WParam, LParam)
}

fn StartMouseHook() {
    std::thread::Builder::new().name("hud-mouse".into()).spawn(|| unsafe {
        let H = SetWindowsHookExW(WH_MOUSE_LL, Some(MouseProc), GetModuleHandleW(null()), 0);
        if H.is_null() { eprintln!("hook souris indisponible : le HUD ne sera pas déplaçable"); return; }
        let mut M: MSG = std::mem::zeroed();
        while GetMessageW(&mut M, null_mut(), 0, 0) > 0 {
            TranslateMessage(&M);
            DispatchMessageW(&M);
        }
    }).ok();
}
