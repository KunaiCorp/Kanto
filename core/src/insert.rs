// Insertion into the foreground window (D5, D10, D20)
//   ≤ 200 characters: simulated Unicode typing; beyond that: clipboard + Ctrl+V then restore (300 ms)
//   elevated window (UIPI): text left in the clipboard, the user pastes it
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::thread::sleep;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Marker on our simulated keystrokes: the double Ctrl hook ignores them
pub const OWN_MARK: usize = 0x5753_4F46;
pub const TYPE_MAX_CHARS: usize = 200;
const CF_UNICODETEXT: u32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Typed,
    Clipboard,
    Admin,
    Skipped,
}

fn W(S: &str) -> Vec<u16> {
    S.encode_utf16().chain(std::iter::once(0)).collect()
}

fn Key(Vk: u16, Scan: u16, Flags: u32) -> INPUT {
    let mut I: INPUT = unsafe { zeroed() };
    I.r#type = INPUT_KEYBOARD;
    I.Anonymous.ki = KEYBDINPUT { wVk: Vk, wScan: Scan, dwFlags: Flags, time: 0, dwExtraInfo: OWN_MARK };
    I
}

fn Send(V: &[INPUT]) -> u32 {
    unsafe { SendInput(V.len() as u32, V.as_ptr(), size_of::<INPUT>() as i32) }
}

/// `ShiftEnter`: line break sent as Shift+Enter
pub fn TypeText(Text: &str, ShiftEnter: bool) -> bool {
    let mut V = Vec::new();
    for C in Text.chars() {
        if C == '\r' { continue; }
        if C == '\n' {
            if ShiftEnter { V.push(Key(VK_SHIFT, 0, 0)); }
            V.push(Key(VK_RETURN, 0, 0));
            V.push(Key(VK_RETURN, 0, KEYEVENTF_KEYUP));
            if ShiftEnter { V.push(Key(VK_SHIFT, 0, KEYEVENTF_KEYUP)); }
            continue;
        }
        let mut B = [0u16; 2];
        for U in C.encode_utf16(&mut B) {
            V.push(Key(0, *U, KEYEVENTF_UNICODE));
            V.push(Key(0, *U, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    Send(&V) as usize == V.len()
}

pub fn Backspace(N: usize) {
    let mut V = Vec::new();
    for _ in 0..N {
        V.push(Key(VK_BACK, 0, 0));
        V.push(Key(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    Send(&V);
}

fn CtrlV() {
    Send(&[Key(VK_CONTROL, 0, 0), Key(0x56, 0, 0), Key(0x56, 0, KEYEVENTF_KEYUP), Key(VK_CONTROL, 0, KEYEVENTF_KEYUP)]);
}

// ---------- clipboard ----------

pub struct ClipSnapshot(Vec<(u32, Vec<u8>)>);

fn OpenClip() -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(null_mut()) } != 0 { return true; }
        sleep(Duration::from_millis(10));
    }
    false
}

pub fn SaveClipboard() -> ClipSnapshot {
    let mut Out = Vec::new();
    if !OpenClip() { return ClipSnapshot(Out); }
    unsafe {
        let mut F = EnumClipboardFormats(0);
        while F != 0 {
            // GDI formats (bitmap, palette, metafiles): not HGLOBALs
            if ![2u32, 3, 9, 14].contains(&F) {
                let H = GetClipboardData(F);
                if !H.is_null() {
                    let Size = GlobalSize(H as HGLOBAL);
                    let P = GlobalLock(H as HGLOBAL) as *const u8;
                    if !P.is_null() && Size > 0 {
                        Out.push((F, std::slice::from_raw_parts(P, Size).to_vec()));
                        GlobalUnlock(H as HGLOBAL);
                    }
                }
            }
            F = EnumClipboardFormats(F);
        }
        CloseClipboard();
    }
    ClipSnapshot(Out)
}

fn PutGlobal(Format: u32, Bytes: &[u8]) {
    unsafe {
        let H = GlobalAlloc(GMEM_MOVEABLE, Bytes.len());
        let P = GlobalLock(H) as *mut u8;
        std::ptr::copy_nonoverlapping(Bytes.as_ptr(), P, Bytes.len());
        GlobalUnlock(H);
        SetClipboardData(Format, H as HANDLE);
    }
}

/// Text to the clipboard; `Private`: excluded from Win+V history and cloud sync
pub fn SetClipboardText(Text: &str, Private: bool) {
    if !OpenClip() { return; }
    unsafe {
        EmptyClipboard();
        let U: Vec<u8> = W(Text).iter().flat_map(|u| u.to_le_bytes()).collect();
        PutGlobal(CF_UNICODETEXT, &U);
        if Private {
            PutGlobal(RegisterClipboardFormatW(W("ExcludeClipboardContentFromMonitorProcessing").as_ptr()), &[0u8; 4]);
            PutGlobal(RegisterClipboardFormatW(W("CanIncludeInClipboardHistory").as_ptr()), &0u32.to_le_bytes());
            PutGlobal(RegisterClipboardFormatW(W("CanUploadToCloudClipboard").as_ptr()), &0u32.to_le_bytes());
        }
        CloseClipboard();
    }
}

pub fn RestoreClipboard(S: &ClipSnapshot) {
    if !OpenClip() { return; }
    unsafe {
        EmptyClipboard();
        for (F, B) in &S.0 { PutGlobal(*F, B); }
        CloseClipboard();
    }
}

// ---------- target window ----------

fn IntegrityOfProcess(Pid: u32) -> Option<u32> {
    unsafe {
        let P = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, Pid);
        if P.is_null() { return None; }
        let mut T: HANDLE = null_mut();
        let Opened = OpenProcessToken(P, TOKEN_QUERY, &mut T) != 0;
        CloseHandle(P);
        if !Opened { return None; }
        let mut Buf = [0u8; 256];
        let mut Len = 0u32;
        let R = GetTokenInformation(T, TokenIntegrityLevel, Buf.as_mut_ptr() as *mut c_void, Buf.len() as u32, &mut Len);
        CloseHandle(T);
        if R == 0 { return None; }
        let L = &*(Buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let Count = *GetSidSubAuthorityCount(L.Label.Sid);
        Some(*GetSidSubAuthority(L.Label.Sid, (Count - 1) as u32))
    }
}

/// true if injection into this window will be blocked by UIPI (more elevated or inaccessible process)
pub fn IsElevatedTarget(Hwnd: HWND) -> bool {
    let mut Pid = 0u32;
    unsafe { GetWindowThreadProcessId(Hwnd, &mut Pid) };
    if Pid == std::process::id() { return false; }
    match (IntegrityOfProcess(std::process::id()), IntegrityOfProcess(Pid)) {
        (Some(M), Some(T)) => T > M,
        (_, None) => true,
        _ => false,
    }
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

/// Main window classes where we always paste instead of typing
const PASTE_CLASSES: &[&str] = &["Notepad"];

/// Custom text block (D37). Multi-line, always pasted: a typed Enter keystroke
/// would send the message in a messaging app.
pub fn InsertBlock(Hwnd: HWND, Text: &str, ShiftEnter: bool) -> Method {
    if !Text.contains('\n') || IsElevatedTarget(Hwnd) { return Insert(Hwnd, Text, ShiftEnter); }
    Paste(&Text.replace('\n', "\r\n"));
    Method::Clipboard
}

fn Paste(Text: &str) {
    let Before = SaveClipboard();
    SetClipboardText(Text, true);
    CtrlV();
    sleep(Duration::from_millis(300));
    RestoreClipboard(&Before);
}

/// Inserts `Text` into window `Hwnd` (which must be in the foreground) per D20 / D10
pub fn Insert(Hwnd: HWND, Text: &str, ShiftEnter: bool) -> Method {
    if Text.is_empty() { return Method::Skipped; }
    if IsElevatedTarget(Hwnd) {
        SetClipboardText(Text, false); // the user must be able to paste it: no exclusion
        return Method::Admin;
    }
    // Windows 11 Notepad: simulated typing (VK_PACKET) arrives there turned into dots ("On peut ……",
    // real test) while the same RichEditD2DPT control hosted elsewhere receives the text intact: always paste
    let ForcePaste = PASTE_CLASSES.contains(&ClassName(Hwnd).as_str());
    // line breaks always go through typing (Shift+Enter if set); otherwise clipboard above the threshold
    if !ForcePaste && (Text.chars().count() <= TYPE_MAX_CHARS || (ShiftEnter && Text.contains('\n'))) {
        TypeText(Text, ShiftEnter);
        return Method::Typed;
    }
    Paste(Text);
    Method::Clipboard
}
