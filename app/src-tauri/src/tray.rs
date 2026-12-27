// Notification area: state icon (D13), left click = start / stop listening, double-click = open the panel, menu
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};
use kanto_core::{State, Tr, TrF};

static CLICK_SEQ: AtomicU64 = AtomicU64::new(0);
static MENU: Mutex<Option<Menu<Wry>>> = Mutex::new(None);
/// in the menu only when a new version is known
static UPDATE_ITEM: Mutex<Option<MenuItem<Wry>>> = Mutex::new(None);
static TOGGLE_ITEM: Mutex<Option<MenuItem<Wry>>> = Mutex::new(None);
/// fixed "Settings" and "Quit" lines, renamed on language change
static FIXED_ITEMS: Mutex<Option<(MenuItem<Wry>, MenuItem<Wry>)>> = Mutex::new(None);

fn SettingsLabel() -> &'static str { Tr!("Réglages…", "Settings…") }
fn QuitLabel() -> &'static str { Tr!("Quitter Kanto", "Quit Kanto") }
fn UpdateLabel(V: &str) -> String { TrF!("Nouvelle version : Kanto {}…", "New version: Kanto {}…", V) }

pub fn Init(App: &AppHandle) -> tauri::Result<()> {
    let Toggle = MenuItem::with_id(App, "toggle", Tr!("Démarrer l'écoute (Ctrl ×2)", "Start listening (Ctrl ×2)"), false, None::<&str>)?;
    let Settings = MenuItem::with_id(App, "settings", SettingsLabel(), true, None::<&str>)?;
    let Quit = MenuItem::with_id(App, "quit", QuitLabel(), true, None::<&str>)?;
    let Sep = tauri::menu::PredefinedMenuItem::separator(App)?;
    let M = Menu::with_items(App, &[&Toggle, &Settings, &Sep, &Quit])?;
    *MENU.lock().unwrap() = Some(M.clone());
    *TOGGLE_ITEM.lock().unwrap() = Some(Toggle);
    *FIXED_ITEMS.lock().unwrap() = Some((Settings, Quit));
    TrayIconBuilder::with_id("main")
        .icon(crate::icon::ForState(State::Loading))
        .tooltip(Tr!("Kanto : chargement des modèles…", "Kanto: loading models…"))
        .menu(&M)
        .show_menu_on_left_click(false)
        .on_menu_event(|App, E| match E.id.as_ref() {
            "toggle" => crate::Toggle(),
            "settings" => crate::OpenSettings(App),
            "update" => crate::updates::OpenPage(),
            "quit" => App.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|Tray, E| match E {
            // Single click: toggle deferred by the double-click delay, cancelled if a double-click follows
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                let Id = CLICK_SEQ.fetch_add(1, SeqCst) + 1;
                let Delay = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(Delay + 40));
                    if CLICK_SEQ.load(SeqCst) == Id { crate::Toggle(); }
                });
            }
            // Double-click: opens the panel (cancels the pending toggle)
            TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => {
                CLICK_SEQ.fetch_add(1, SeqCst);
                crate::OpenSettings(Tray.app_handle());
            }
            _ => {}
        })
        .build(App)?;
    Ok(())
}

/// Renames the menu and tooltip in the new language
pub fn SetLanguage(App: &AppHandle) {
    // locks released before menu calls, which run on the main thread
    let Fixed = FIXED_ITEMS.lock().unwrap().clone();
    if let Some((S, Q)) = Fixed {
        let _ = S.set_text(SettingsLabel());
        let _ = Q.set_text(QuitLabel());
    }
    let Update = UPDATE_ITEM.lock().unwrap().clone();
    if let (Some(I), Some(V)) = (Update, crate::updates::Available()) { let _ = I.set_text(UpdateLabel(&V)); }
    SetState(App, crate::CurrentState());
}

/// Adds, renames or removes the "New version" line at the top of the menu
pub fn SetUpdate(App: &AppHandle, Version: Option<&str>) {
    // locks released before menu calls, which run on the main thread
    let Some(M) = MENU.lock().unwrap().clone() else { return };
    let Old = UPDATE_ITEM.lock().unwrap().take();
    if let Some(I) = Old { let _ = M.remove(&I); }
    if let Some(V) = Version {
        if let Ok(I) = MenuItem::with_id(App, "update", UpdateLabel(V), true, None::<&str>) {
            let _ = M.insert(&I, 0);
            *UPDATE_ITEM.lock().unwrap() = Some(I);
        }
    }
    SetState(App, crate::CurrentState());
}

pub fn SetState(App: &AppHandle, St: State) {
    let Tip = match St {
        State::Loading => Tr!("Kanto : chargement des modèles…", "Kanto: loading models…"),
        State::Idle => Tr!("Kanto : écoute coupée (Ctrl ×2 pour dicter)", "Kanto: not listening (Ctrl ×2 to dictate)"),
        State::Listening | State::Speech | State::Busy => Tr!("Kanto : à l'écoute (Ctrl ×2 pour couper)", "Kanto: listening (Ctrl ×2 to stop)"),
        State::Error => Tr!("Kanto : à configurer (clic droit → Réglages…)", "Kanto: setup needed (right-click → Settings…)"),
    };
    if let Some(T) = App.tray_by_id("main") {
        let _ = T.set_icon(Some(crate::icon::ForState(St)));
        let Tip = match crate::updates::Available() { Some(V) => TrF!("{}\nNouvelle version : {}", "{}\nNew version: {}", Tip, V), None => Tip.to_string() };
        let _ = T.set_tooltip(Some(Tip));
    }
    if let Some(I) = TOGGLE_ITEM.lock().unwrap().as_ref() {
        let Active = matches!(St, State::Listening | State::Speech | State::Busy);
        let _ = I.set_text(if Active { Tr!("Couper l'écoute (Ctrl ×2)", "Stop listening (Ctrl ×2)") } else { Tr!("Démarrer l'écoute (Ctrl ×2)", "Start listening (Ctrl ×2)") });
        let _ = I.set_enabled(!matches!(St, State::Loading));
    }
}
