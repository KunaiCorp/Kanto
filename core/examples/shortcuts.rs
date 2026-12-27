#![allow(non_snake_case)]
// Checks both shortcuts (D15) with simulated keystrokes: double Ctrl then Ctrl+Alt+Space
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use kanto_core::Shortcut;

static HITS: AtomicU32 = AtomicU32::new(0);

fn K(Vk: u16, Up: bool) -> INPUT {
    let mut I: INPUT = unsafe { zeroed() };
    I.r#type = INPUT_KEYBOARD;
    I.Anonymous.ki = KEYBDINPUT { wVk: Vk, wScan: 0, dwFlags: if Up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
    I
}
fn Send(V: &[INPUT]) { unsafe { SendInput(V.len() as u32, V.as_ptr(), size_of::<INPUT>() as i32) }; }
fn DoubleCtrl() {
    for _ in 0..2 { Send(&[K(VK_LCONTROL, false)]); std::thread::sleep(Duration::from_millis(40)); Send(&[K(VK_LCONTROL, true)]); std::thread::sleep(Duration::from_millis(80)); }
}
fn CtrlAltSpace() {
    Send(&[K(VK_LCONTROL, false), K(VK_LMENU, false), K(VK_SPACE, false), K(VK_SPACE, true), K(VK_LMENU, true), K(VK_LCONTROL, true)]);
}
fn Check(Name: &str, Expected: u32, F: impl Fn()) {
    let N0 = HITS.load(SeqCst);
    F();
    std::thread::sleep(Duration::from_millis(600));
    let N = HITS.load(SeqCst) - N0;
    println!("{} {Name}: {N} trigger(s), expected {Expected}", if N == Expected { "[OK]" } else { "[KO]" });
}

fn main() {
    kanto_core::hotkey::Install(|| { HITS.fetch_add(1, SeqCst); }).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    Check("double Ctrl mode: double Ctrl", 1, DoubleCtrl);
    Check("double Ctrl mode: Ctrl+Alt+Space", 0, CtrlAltSpace);
    println!("switch: {:?}", kanto_core::hotkey::SetShortcut(Shortcut::CtrlAltSpace));
    Check("Ctrl+Alt+Space mode: Ctrl+Alt+Space", 1, CtrlAltSpace);
    Check("Ctrl+Alt+Space mode: double Ctrl", 0, DoubleCtrl);
    println!("switch: {:?}", kanto_core::hotkey::SetShortcut(Shortcut::DoubleCtrl));
    Check("back to double Ctrl: double Ctrl", 1, DoubleCtrl);
    Check("back to double Ctrl: Ctrl+Alt+Space", 0, CtrlAltSpace);
}
