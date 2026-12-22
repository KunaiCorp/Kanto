#![allow(non_snake_case)]
// Spike Whisper_soft : insertion de texte dans une autre fenêtre + double Ctrl
// Modes :
//   auto    : tests automatiques contre une fenêtre cible lancée dans un 2e processus (EDIT Win32)
//   manual  : compte à rebours puis frappe dans la fenêtre qui a le focus (test des vraies apps)
//   hook    : affiche les doubles Ctrl détectés pendant 30 s
//   target  : (interne) fenêtre cible du mode auto

mod detector;

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CF_UNICODETEXT: u32 = 13;
// Marqueur posé sur nos propres frappes simulées : le détecteur les ignore (ex. Ctrl+V de l'insertion)
const OWN_MARK: usize = 0x5753_4F46; // "WSOF"
const TEST_MARK: usize = 0x5445_5354;
const TARGET_CLASS: &str = "WsSpikeTarget";

fn W(S: &str) -> Vec<u16> {
    S.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------- Frappe simulée ----------

fn KeyInput(Vk: u16, Scan: u16, Flags: u32, Mark: usize) -> INPUT {
    let mut I: INPUT = unsafe { zeroed() };
    I.r#type = INPUT_KEYBOARD;
    I.Anonymous.ki = KEYBDINPUT { wVk: Vk, wScan: Scan, dwFlags: Flags, time: 0, dwExtraInfo: Mark };
    I
}

fn Send(Inputs: &[INPUT]) -> u32 {
    unsafe { SendInput(Inputs.len() as u32, Inputs.as_ptr(), size_of::<INPUT>() as i32) }
}

/// Texte → séquence SendInput Unicode (une paire down/up par unité UTF-16, Entrée pour \n)
fn UnicodeInputs(Text: &str) -> Vec<INPUT> {
    let mut V = Vec::new();
    for C in Text.chars() {
        if C == '\r' { continue; }
        if C == '\n' {
            V.push(KeyInput(VK_RETURN, 0, 0, OWN_MARK));
            V.push(KeyInput(VK_RETURN, 0, KEYEVENTF_KEYUP, OWN_MARK));
            continue;
        }
        let mut Buf = [0u16; 2];
        for U in C.encode_utf16(&mut Buf) {
            V.push(KeyInput(0, *U, KEYEVENTF_UNICODE, OWN_MARK));
            V.push(KeyInput(0, *U, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, OWN_MARK));
        }
    }
    V
}

fn TypeText(Text: &str) -> (u32, usize) {
    let V = UnicodeInputs(Text);
    (Send(&V), V.len())
}

fn CtrlCombo(Vk: u16) {
    Send(&[
        KeyInput(VK_CONTROL, 0, 0, OWN_MARK),
        KeyInput(Vk, 0, 0, OWN_MARK),
        KeyInput(Vk, 0, KEYEVENTF_KEYUP, OWN_MARK),
        KeyInput(VK_CONTROL, 0, KEYEVENTF_KEYUP, OWN_MARK),
    ]);
}

// ---------- Presse-papier : sauvegarde / restauration de tous les formats HGLOBAL ----------

struct ClipSnapshot(Vec<(u32, Vec<u8>)>);

fn OpenClip() -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(null_mut()) } != 0 { return true; }
        sleep(Duration::from_millis(10));
    }
    false
}

fn SaveClipboard() -> ClipSnapshot {
    let mut Out = Vec::new();
    if !OpenClip() { return ClipSnapshot(Out); }
    unsafe {
        let mut F = EnumClipboardFormats(0);
        while F != 0 {
            // formats GDI (bitmap, palette, métafichier) : pas des HGLOBAL, ignorés dans le spike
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

/// Texte au presse-papier, exclu de l'historique Win+V et de la synchro cloud
fn SetClipboardText(Text: &str) {
    if !OpenClip() { return; }
    unsafe {
        EmptyClipboard();
        let U: Vec<u8> = W(Text).iter().flat_map(|u| u.to_le_bytes()).collect();
        PutGlobal(CF_UNICODETEXT, &U);
        let Excl = RegisterClipboardFormatW(W("ExcludeClipboardContentFromMonitorProcessing").as_ptr());
        PutGlobal(Excl, &[0u8; 4]);
        let Hist = RegisterClipboardFormatW(W("CanIncludeInClipboardHistory").as_ptr());
        PutGlobal(Hist, &0u32.to_le_bytes());
        let Cloud = RegisterClipboardFormatW(W("CanUploadToCloudClipboard").as_ptr());
        PutGlobal(Cloud, &0u32.to_le_bytes());
        CloseClipboard();
    }
}

fn RestoreClipboard(S: &ClipSnapshot) {
    if !OpenClip() { return; }
    unsafe {
        EmptyClipboard();
        for (F, B) in &S.0 { PutGlobal(*F, B); }
        CloseClipboard();
    }
}

fn ClipboardText() -> Option<String> {
    if !OpenClip() { return None; }
    unsafe {
        let H = GetClipboardData(CF_UNICODETEXT);
        let R = if H.is_null() { None } else {
            let P = GlobalLock(H as HGLOBAL) as *const u16;
            let mut N = 0;
            while *P.add(N) != 0 { N += 1; }
            let S = String::from_utf16_lossy(std::slice::from_raw_parts(P, N));
            GlobalUnlock(H as HGLOBAL);
            Some(S)
        };
        CloseClipboard();
        R
    }
}

// ---------- Niveau d'intégrité de la fenêtre au premier plan (UIPI, D10) ----------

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

fn IntegrityName(L: Option<u32>) -> String {
    match L {
        None => "inaccessible (probablement élevé ou protégé)".into(),
        Some(V) if V >= 0x4000 => format!("système (0x{V:X})"),
        Some(V) if V >= 0x3000 => format!("élevé / administrateur (0x{V:X})"),
        Some(V) if V >= 0x2000 => format!("moyen / standard (0x{V:X})"),
        Some(V) => format!("bas (0x{V:X})"),
    }
}

/// true si l'injection dans cette fenêtre sera bloquée par UIPI
fn TargetBlocked(Hwnd: HWND) -> (bool, String) {
    let mut Pid = 0u32;
    unsafe { GetWindowThreadProcessId(Hwnd, &mut Pid) };
    let Mine = IntegrityOfProcess(std::process::id());
    let Theirs = IntegrityOfProcess(Pid);
    let Blocked = match (Mine, Theirs) { (Some(M), Some(T)) => T > M, (_, None) => true, _ => false };
    (Blocked, format!("cible pid {Pid} : {} ; nous : {}", IntegrityName(Theirs), IntegrityName(Mine)))
}

fn WindowTitle(H: HWND) -> String {
    let mut B = [0u16; 256];
    let N = unsafe { GetWindowTextW(H, B.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&B[..N as usize])
}

// ---------- Hook clavier bas niveau (double Ctrl, D15) ----------

static DETECTED: AtomicU32 = AtomicU32::new(0);
static DET: Mutex<Option<detector::DoubleCtrl>> = Mutex::new(None);

unsafe extern "system" fn HookProc(Code: i32, WParam: WPARAM, LParam: LPARAM) -> LRESULT {
    if Code == HC_ACTION as i32 {
        let K = &*(LParam as *const KBDLLHOOKSTRUCT);
        if K.dwExtraInfo != OWN_MARK {
            let Up = WParam == WM_KEYUP as usize || WParam == WM_SYSKEYUP as usize;
            let IsCtrl = [VK_CONTROL, VK_LCONTROL, VK_RCONTROL].contains(&(K.vkCode as u16));
            let Ev = match (IsCtrl, Up) {
                (true, false) => Some(detector::Key::CtrlDown),
                (true, true) => Some(detector::Key::CtrlUp),
                (false, false) => Some(detector::Key::OtherDown),
                _ => None,
            };
            if let Some(E) = Ev {
                if let Some(D) = DET.lock().unwrap().as_mut() {
                    if D.Feed(E, K.time) {
                        let N = DETECTED.fetch_add(1, Ordering::SeqCst) + 1;
                        println!("    [hook] double Ctrl détecté (#{N})");
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), Code, WParam, LParam)
}

fn StartHook() {
    *DET.lock().unwrap() = Some(detector::DoubleCtrl::new(300, 400));
    std::thread::spawn(|| unsafe {
        let H = SetWindowsHookExW(WH_KEYBOARD_LL, Some(HookProc), GetModuleHandleW(null()), 0);
        if H.is_null() { eprintln!("SetWindowsHookExW a échoué : {}", GetLastError()); return; }
        let mut M: MSG = zeroed();
        while GetMessageW(&mut M, null_mut(), 0, 0) > 0 {
            TranslateMessage(&M);
            DispatchMessageW(&M);
        }
    });
    sleep(Duration::from_millis(200));
}

fn TapCtrl(HoldMs: u64, Vk: u16, Mark: usize) {
    Send(&[KeyInput(Vk, 0, 0, Mark)]);
    sleep(Duration::from_millis(HoldMs));
    Send(&[KeyInput(Vk, 0, KEYEVENTF_KEYUP, Mark)]);
}

// ---------- Fenêtre cible (processus séparé) ----------

unsafe extern "system" fn TargetProc(H: HWND, Msg: u32, WP: WPARAM, LP: LPARAM) -> LRESULT {
    match Msg {
        WM_CREATE => {
            // WS_TARGET_EDIT_CLASS=RichEditD2DPT : même contrôle que le Bloc-notes de Windows 11 (msftedit.dll)
            let Class = std::env::var("WS_TARGET_EDIT_CLASS").unwrap_or("EDIT".into());
            // RichEditD2DPT n'existe que dans le riched20.dll livré avec le Bloc-notes : WS_TARGET_EDIT_DLL=<chemin>
            if Class != "EDIT" {
                let Dll = std::env::var("WS_TARGET_EDIT_DLL").unwrap_or("msftedit.dll".into());
                if windows_sys::Win32::System::LibraryLoader::LoadLibraryW(W(&Dll).as_ptr()).is_null() { eprintln!("chargement {Dll} impossible"); }
            }
            let E = CreateWindowExW(0, W(&Class).as_ptr(), W("").as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                0, 0, 600, 400, H, 1 as HMENU, GetModuleHandleW(null()), null());
            SetFocus(E);
            0
        }
        WM_SETFOCUS => { SetFocus(GetDlgItem(H, 1)); 0 }
        WM_SIZE => {
            let (Wd, Ht) = ((LP & 0xFFFF) as i32, ((LP >> 16) & 0xFFFF) as i32);
            MoveWindow(GetDlgItem(H, 1), 0, 0, Wd, Ht, 1);
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(H, Msg, WP, LP),
    }
}

fn RunTarget() {
    unsafe {
        let Inst = GetModuleHandleW(null());
        let Cls = W(TARGET_CLASS);
        let mut Wc: WNDCLASSW = zeroed();
        Wc.lpfnWndProc = Some(TargetProc);
        Wc.hInstance = Inst;
        Wc.lpszClassName = Cls.as_ptr();
        Wc.hbrBackground = (5usize + 1) as *mut c_void;
        RegisterClassW(&Wc);
        let H = CreateWindowExW(0, Cls.as_ptr(), W("Whisper_soft : cible de test (fermeture auto)").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 200, 640, 420, null_mut(), null_mut(), Inst, null());
        SetForegroundWindow(H);
        let mut M: MSG = zeroed();
        while GetMessageW(&mut M, null_mut(), 0, 0) > 0 {
            TranslateMessage(&M);
            DispatchMessageW(&M);
        }
    }
}

fn EditText(Edit: HWND) -> String {
    unsafe {
        let N = SendMessageW(Edit, WM_GETTEXTLENGTH, 0, 0) as usize;
        let mut B = vec![0u16; N + 1];
        let R = SendMessageW(Edit, WM_GETTEXT, B.len(), B.as_mut_ptr() as LPARAM) as usize;
        String::from_utf16_lossy(&B[..R]).replace("\r\n", "\n")
    }
}

fn ClearEdit(Edit: HWND) {
    unsafe { SendMessageW(Edit, WM_SETTEXT, 0, W("").as_ptr() as LPARAM) };
}

/// Attend que le texte attendu apparaisse ; renvoie le délai en ms
fn WaitText(Edit: HWND, Expected: &str, TimeoutMs: u64) -> Option<u128> {
    let T0 = Instant::now();
    while T0.elapsed() < Duration::from_millis(TimeoutMs) {
        if EditText(Edit) == Expected { return Some(T0.elapsed().as_millis()); }
        sleep(Duration::from_millis(2));
    }
    None
}

fn ForceForeground(H: HWND) -> bool {
    unsafe {
        for _ in 0..3 {
            // astuce classique : une frappe Alt simulée lève le verrou de premier plan
            Send(&[KeyInput(VK_MENU, 0, 0, OWN_MARK), KeyInput(VK_MENU, 0, KEYEVENTF_KEYUP, OWN_MARK)]);
            SetForegroundWindow(H);
            sleep(Duration::from_millis(150));
            if GetForegroundWindow() == H { return true; }
        }
        false
    }
}

struct Report { Ok: u32, Ko: u32 }
impl Report {
    fn Check(&mut self, Name: &str, Pass: bool, Detail: String) {
        if Pass { self.Ok += 1 } else { self.Ko += 1 }
        println!("{} {Name} : {Detail}", if Pass { "[OK]" } else { "[KO]" });
    }
}

fn RunAuto() -> i32 {
    let Exe = std::env::current_exe().unwrap();
    let mut Child = Command::new(Exe).arg("target").spawn().expect("lancement cible");
    let Cls = W(TARGET_CLASS);
    let mut Hwnd: HWND = null_mut();
    for _ in 0..100 {
        Hwnd = unsafe { FindWindowW(Cls.as_ptr(), null()) };
        if !Hwnd.is_null() { break; }
        sleep(Duration::from_millis(50));
    }
    let mut R = Report { Ok: 0, Ko: 0 };
    if Hwnd.is_null() { println!("[KO] fenêtre cible introuvable"); let _ = Child.kill(); return 1; }
    let Edit = unsafe { FindWindowExW(Hwnd, null_mut(), W("EDIT").as_ptr(), null()) };
    let Fg = ForceForeground(Hwnd);
    R.Check("Premier plan", Fg, format!("« {} »", WindowTitle(unsafe { GetForegroundWindow() })));
    // sécurité : on ne frappe jamais si la cible n'a pas le focus (sinon les touches iraient ailleurs)
    let Guard = || unsafe { GetForegroundWindow() == Hwnd };
    if !Fg { let _ = Child.kill(); println!("Abandon : la cible n'a pas obtenu le focus."); return 1; }
    let (Blocked, Info) = TargetBlocked(Hwnd);
    R.Check("Détection UIPI (cible standard → non bloquée)", !Blocked, Info);

    // 1. Frappe Unicode : accents, ligatures, guillemets, emoji (paire de substitution), retour ligne
    let T1 = "Événement à 10 h : « déploiement » de l'agent, œuvre, ç, ù, ß, 🎤\nLigne 2 ✓";
    if !Guard() { println!("Abandon : focus perdu"); let _ = Child.kill(); return 1; }
    let T0 = Instant::now();
    let (Sent, Total) = TypeText(T1);
    let D = WaitText(Edit, T1, 3000);
    R.Check("SendInput Unicode (court)", Sent as usize == Total && D.is_some(),
        format!("{Sent}/{Total} évènements, texte identique en {} ms ; reçu « {} »", T0.elapsed().as_millis(), EditText(Edit)));

    // 2. Texte long : débit de la frappe simulée
    ClearEdit(Edit);
    let T2: String = "Le déploiement de Windows 11 est prévu pour janvier. ".repeat(20);
    if !Guard() { println!("Abandon : focus perdu"); let _ = Child.kill(); return 1; }
    let T0 = Instant::now();
    TypeText(&T2);
    let D2 = WaitText(Edit, &T2, 15000);
    let Ms = T0.elapsed().as_millis();
    R.Check("SendInput Unicode (long)", D2.is_some(),
        format!("{} caractères en {Ms} ms ({:.0} car/s)", T2.chars().count(), T2.chars().count() as f64 / (Ms.max(1) as f64 / 1000.0)));

    // 3. Presse-papier + Ctrl+V, puis restauration du contenu d'origine
    ClearEdit(Edit);
    let UserClip = SaveClipboard(); // presse-papier réel de l'utilisateur, remis à la fin du test
    SetClipboardText("CONTENU UTILISATEUR D'ORIGINE");
    let Before = SaveClipboard();
    let T3 = T2.clone();
    if !Guard() { println!("Abandon : focus perdu"); let _ = Child.kill(); return 1; }
    let T0 = Instant::now();
    SetClipboardText(&T3);
    CtrlCombo(0x56); // V
    let D3 = WaitText(Edit, &T3, 5000);
    let PasteMs = T0.elapsed().as_millis();
    RestoreClipboard(&Before);
    let After = ClipboardText();
    R.Check("Presse-papier + Ctrl+V (long)", D3.is_some(), format!("{} caractères collés en {PasteMs} ms", T3.chars().count()));
    R.Check("Restauration du presse-papier", After.as_deref() == Some("CONTENU UTILISATEUR D'ORIGINE"),
        format!("{} format(s) sauvegardé(s), contenu après : {:?}", Before.0.len(), After));
    RestoreClipboard(&UserClip);

    // 4. Double Ctrl via le hook bas niveau (frappes simulées marquées TEST, donc comptées)
    if !Guard() { println!("Abandon : focus perdu"); let _ = Child.kill(); return 1; }
    ClearEdit(Edit);
    StartHook();
    let Cases: [(&str, u32, Box<dyn Fn()>); 6] = [
        ("double Ctrl rapide", 1, Box::new(|| { TapCtrl(50, VK_LCONTROL, TEST_MARK); sleep(Duration::from_millis(120)); TapCtrl(50, VK_LCONTROL, TEST_MARK); })),
        ("double Ctrl lent (> 400 ms)", 0, Box::new(|| { TapCtrl(50, VK_LCONTROL, TEST_MARK); sleep(Duration::from_millis(600)); TapCtrl(50, VK_LCONTROL, TEST_MARK); })),
        ("Ctrl+A puis Ctrl", 0, Box::new(|| {
            Send(&[KeyInput(VK_LCONTROL, 0, 0, TEST_MARK), KeyInput(0x41, 0, 0, TEST_MARK), KeyInput(0x41, 0, KEYEVENTF_KEYUP, TEST_MARK), KeyInput(VK_LCONTROL, 0, KEYEVENTF_KEYUP, TEST_MARK)]);
            sleep(Duration::from_millis(100)); TapCtrl(50, VK_LCONTROL, TEST_MARK); })),
        ("Ctrl maintenu 500 ms puis Ctrl", 0, Box::new(|| { TapCtrl(500, VK_LCONTROL, TEST_MARK); sleep(Duration::from_millis(100)); TapCtrl(50, VK_LCONTROL, TEST_MARK); })),
        ("Ctrl gauche puis Ctrl droit", 1, Box::new(|| { TapCtrl(50, VK_LCONTROL, TEST_MARK); sleep(Duration::from_millis(120)); TapCtrl(50, VK_RCONTROL, TEST_MARK); })),
        ("nos propres Ctrl (marqueur interne) ignorés", 0, Box::new(|| { TapCtrl(50, VK_LCONTROL, OWN_MARK); sleep(Duration::from_millis(120)); TapCtrl(50, VK_LCONTROL, OWN_MARK); })),
    ];
    for (Name, Expected, F) in Cases.iter() {
        let N0 = DETECTED.load(Ordering::SeqCst);
        F();
        sleep(Duration::from_millis(700)); // laisse expirer la fenêtre de 400 ms entre deux cas
        let N = DETECTED.load(Ordering::SeqCst) - N0;
        R.Check(&format!("Hook : {Name}"), N == *Expected, format!("{N} détection(s), attendu {Expected}"));
    }

    unsafe { PostMessageW(Hwnd, WM_CLOSE, 0, 0) };
    sleep(Duration::from_millis(300));
    let _ = Child.kill();
    println!("\nRésultat : {} OK, {} KO", R.Ok, R.Ko);
    if R.Ko == 0 { 0 } else { 1 }
}

fn RunManual() {
    let Phrase = "Test Whisper_soft : é è à ç œ « guillemets » 🎤, fin.";
    println!("Mets le focus dans la fenêtre à tester (VS Code, navigateur, Teams, terminal, Office…).");
    for S in (1..=5).rev() { println!("  frappe dans {S} s…"); sleep(Duration::from_secs(1)); }
    let H = unsafe { GetForegroundWindow() };
    let (Blocked, Info) = TargetBlocked(H);
    println!("Fenêtre : « {} » ; {Info}", WindowTitle(H));
    if Blocked {
        SetClipboardText(Phrase);
        println!("Fenêtre élevée : texte placé dans le presse-papier, Ctrl+V pour coller (comportement D10).");
        return;
    }
    let (Sent, Total) = TypeText(&format!("[frappe] {Phrase}\n"));
    println!("Frappe simulée : {Sent}/{Total} évènements acceptés");
    sleep(Duration::from_millis(800));
    let Before = SaveClipboard();
    SetClipboardText(&format!("[collage] {Phrase}\n"));
    CtrlCombo(0x56);
    sleep(Duration::from_millis(300));
    RestoreClipboard(&Before);
    println!("Collage via presse-papier envoyé, presse-papier restauré. Vérifie les deux lignes dans la fenêtre.");
}

fn RunHook() {
    println!("Fais des doubles Ctrl (et des Ctrl+C, Ctrl maintenu…) pendant 30 s :");
    StartHook();
    sleep(Duration::from_secs(30));
    println!("Total : {} détection(s)", DETECTED.load(Ordering::SeqCst));
}

fn main() {
    let Mode = std::env::args().nth(1).unwrap_or_else(|| "auto".into());
    match Mode.as_str() {
        "target" => RunTarget(),
        "manual" => RunManual(),
        "hook" => RunHook(),
        _ => std::process::exit(RunAuto()),
    }
}
