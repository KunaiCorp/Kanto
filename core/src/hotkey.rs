// Raccourci global (D15) : double Ctrl via hook clavier bas niveau, ou Ctrl+Alt+Espace via RegisterHotKey,
// sur un thread dédié qui possède la boucle de messages
use crate::hotkey_detector::{DoubleCtrl, Key};
use crate::insert::OWN_MARK;
use crate::settings::Shortcut;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

type Callback = Box<dyn Fn() + Send + 'static>;

static STATE: Mutex<Option<(DoubleCtrl, Callback)>> = Mutex::new(None);
static DOUBLE_CTRL: AtomicBool = AtomicBool::new(true);
static THREAD: AtomicU32 = AtomicU32::new(0);
static REPLY: Mutex<Option<Sender<Result<(), String>>>> = Mutex::new(None);
const WM_SET_SHORTCUT: u32 = WM_APP + 1;
const HOTKEY_ID: i32 = 1;

unsafe extern "system" fn HookProc(Code: i32, WParam: WPARAM, LParam: LPARAM) -> LRESULT {
    if Code == HC_ACTION as i32 && DOUBLE_CTRL.load(SeqCst) {
        let K = &*(LParam as *const KBDLLHOOKSTRUCT);
        if K.dwExtraInfo != OWN_MARK {
            let Up = WParam == WM_KEYUP as usize || WParam == WM_SYSKEYUP as usize;
            let IsCtrl = [VK_CONTROL, VK_LCONTROL, VK_RCONTROL].contains(&(K.vkCode as u16));
            let Ev = match (IsCtrl, Up) {
                (true, false) => Some(Key::CtrlDown),
                (true, true) => Some(Key::CtrlUp),
                (false, false) => Some(Key::OtherDown),
                _ => None,
            };
            if let Some(E) = Ev {
                // le hook doit répondre vite : le rappel ne fait qu'envoyer un message au moteur
                if let Ok(mut G) = STATE.try_lock() {
                    if let Some((D, Cb)) = G.as_mut() {
                        if D.Feed(E, K.time) { Cb(); }
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), Code, WParam, LParam)
}

unsafe fn Apply(Mode: u32) -> Result<(), String> {
    UnregisterHotKey(null_mut(), HOTKEY_ID);
    if Mode == 1 {
        if RegisterHotKey(null_mut(), HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE as u32) == 0 {
            DOUBLE_CTRL.store(true, SeqCst);
            return Err("Ctrl+Alt+Espace est déjà utilisé par une autre application".into());
        }
        DOUBLE_CTRL.store(false, SeqCst);
    } else {
        DOUBLE_CTRL.store(true, SeqCst);
    }
    Ok(())
}

/// Installe le raccourci ; `OnShortcut` est appelé sur le thread du raccourci (rester bref)
pub fn Install(OnShortcut: impl Fn() + Send + 'static) -> Result<(), String> {
    *STATE.lock().unwrap() = Some((DoubleCtrl::new(300, 400), Box::new(OnShortcut)));
    let (Tx, Rx) = channel();
    std::thread::Builder::new().name("hotkey".into()).spawn(move || unsafe {
        THREAD.store(GetCurrentThreadId(), SeqCst);
        let H = SetWindowsHookExW(WH_KEYBOARD_LL, Some(HookProc), GetModuleHandleW(null()), 0);
        let _ = Tx.send(if H.is_null() { Err(format!("SetWindowsHookExW : {}", GetLastError())) } else { Ok(()) });
        let mut M: MSG = std::mem::zeroed();
        while GetMessageW(&mut M, null_mut(), 0, 0) > 0 {
            match M.message {
                WM_HOTKEY => {
                    if let Ok(G) = STATE.lock() { if let Some((_, Cb)) = G.as_ref() { Cb(); } }
                }
                WM_SET_SHORTCUT => {
                    let R = Apply(M.wParam as u32);
                    if let Some(S) = REPLY.lock().unwrap().take() { let _ = S.send(R); }
                }
                _ => { TranslateMessage(&M); DispatchMessageW(&M); }
            }
        }
    }).map_err(|e| e.to_string())?;
    Rx.recv().map_err(|e| e.to_string())?
}

/// Change de raccourci (RegisterHotKey doit être appelé sur le thread de la boucle de messages)
pub fn SetShortcut(S: Shortcut) -> Result<(), String> {
    let Id = THREAD.load(SeqCst);
    if Id == 0 { return Err("raccourci non installé".into()); }
    let (Tx, Rx) = channel();
    *REPLY.lock().unwrap() = Some(Tx);
    let Mode = if S == Shortcut::CtrlAltSpace { 1 } else { 0 };
    unsafe { PostThreadMessageW(Id, WM_SET_SHORTCUT, Mode, 0) };
    Rx.recv_timeout(Duration::from_secs(2)).map_err(|_| "pas de réponse du thread du raccourci".to_string())?
}
