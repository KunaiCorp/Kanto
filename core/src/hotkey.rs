// Raccourci global double Ctrl (D15) : hook clavier bas niveau sur un thread dédié
use crate::hotkey_detector::{DoubleCtrl, Key};
use crate::insert::OWN_MARK;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

type Callback = Box<dyn Fn() + Send + 'static>;

static STATE: Mutex<Option<(DoubleCtrl, Callback)>> = Mutex::new(None);

unsafe extern "system" fn HookProc(Code: i32, WParam: WPARAM, LParam: LPARAM) -> LRESULT {
    if Code == HC_ACTION as i32 {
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
                // le hook doit répondre vite : le rappel ne fait qu'envoyer un message (voir lib Tauri)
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

/// Installe le hook ; `OnDoubleCtrl` est appelé sur le thread du hook (rester bref)
pub fn Install(OnDoubleCtrl: impl Fn() + Send + 'static) -> Result<(), String> {
    *STATE.lock().unwrap() = Some((DoubleCtrl::new(300, 400), Box::new(OnDoubleCtrl)));
    let (Tx, Rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("hotkey".into()).spawn(move || unsafe {
        let H = SetWindowsHookExW(WH_KEYBOARD_LL, Some(HookProc), GetModuleHandleW(null()), 0);
        let _ = Tx.send(if H.is_null() { Err(format!("SetWindowsHookExW : {}", GetLastError())) } else { Ok(()) });
        let mut M: MSG = std::mem::zeroed();
        while GetMessageW(&mut M, null_mut(), 0, 0) > 0 {
            TranslateMessage(&M);
            DispatchMessageW(&M);
        }
    }).map_err(|e| e.to_string())?;
    Rx.recv().map_err(|e| e.to_string())?
}
