// Insertion dans la fenêtre au premier plan : frappe Unicode simulée (validée au spike phase 1)
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW};

pub const OWN_MARK: usize = 0x5753_4F46;

fn Key(Vk: u16, Scan: u16, Flags: u32) -> INPUT {
    let mut I: INPUT = unsafe { zeroed() };
    I.r#type = INPUT_KEYBOARD;
    I.Anonymous.ki = KEYBDINPUT { wVk: Vk, wScan: Scan, dwFlags: Flags, time: 0, dwExtraInfo: OWN_MARK };
    I
}

pub fn TypeText(Text: &str) -> usize {
    let mut V = Vec::new();
    for C in Text.chars() {
        if C == '\n' {
            V.push(Key(VK_RETURN, 0, 0));
            V.push(Key(VK_RETURN, 0, KEYEVENTF_KEYUP));
            continue;
        }
        let mut B = [0u16; 2];
        for U in C.encode_utf16(&mut B) {
            V.push(Key(0, *U, KEYEVENTF_UNICODE));
            V.push(Key(0, *U, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    unsafe { SendInput(V.len() as u32, V.as_ptr(), size_of::<INPUT>() as i32) as usize }
}

pub fn Backspace(N: usize) {
    let mut V = Vec::new();
    for _ in 0..N {
        V.push(Key(VK_BACK, 0, 0));
        V.push(Key(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    unsafe { SendInput(V.len() as u32, V.as_ptr(), size_of::<INPUT>() as i32) };
}

pub fn Foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn Title(H: HWND) -> String {
    let mut B = [0u16; 256];
    let N = unsafe { GetWindowTextW(H, B.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&B[..N.max(0) as usize])
}

pub fn ClassName(H: HWND) -> String {
    let mut B = [0u16; 256];
    let N = unsafe { GetClassNameW(H, B.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&B[..N.max(0) as usize])
}
