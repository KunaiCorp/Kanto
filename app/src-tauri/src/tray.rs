// Zone de notification : icône d'état (D13), clic gauche = activer / couper l'écoute, menu
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};
use kanto_core::State;

static TOGGLE_ITEM: Mutex<Option<MenuItem<Wry>>> = Mutex::new(None);

pub fn Init(App: &AppHandle) -> tauri::Result<()> {
    let Toggle = MenuItem::with_id(App, "toggle", "Démarrer l'écoute (Ctrl ×2)", false, None::<&str>)?;
    let Settings = MenuItem::with_id(App, "settings", "Réglages…", true, None::<&str>)?;
    let Quit = MenuItem::with_id(App, "quit", "Quitter Kanto", true, None::<&str>)?;
    let Sep = tauri::menu::PredefinedMenuItem::separator(App)?;
    let M = Menu::with_items(App, &[&Toggle, &Settings, &Sep, &Quit])?;
    *TOGGLE_ITEM.lock().unwrap() = Some(Toggle);
    TrayIconBuilder::with_id("main")
        .icon(crate::icon::ForState(State::Loading))
        .tooltip("Kanto : chargement des modèles…")
        .menu(&M)
        .show_menu_on_left_click(false)
        .on_menu_event(|App, E| match E.id.as_ref() {
            "toggle" => crate::Toggle(),
            "settings" => crate::OpenSettings(App),
            "quit" => App.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|_Tray, E| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = E {
                crate::Toggle();
            }
        })
        .build(App)?;
    Ok(())
}

pub fn SetState(App: &AppHandle, St: State) {
    let Tip = match St {
        State::Loading => "Kanto : chargement des modèles…",
        State::Idle => "Kanto : écoute coupée (Ctrl ×2 pour dicter)",
        State::Listening | State::Speech | State::Busy => "Kanto : à l'écoute (Ctrl ×2 pour couper)",
        State::Error => "Kanto : à configurer (clic droit → Réglages…)",
    };
    if let Some(T) = App.tray_by_id("main") {
        let _ = T.set_icon(Some(crate::icon::ForState(St)));
        let _ = T.set_tooltip(Some(Tip));
    }
    if let Some(I) = TOGGLE_ITEM.lock().unwrap().as_ref() {
        let Active = matches!(St, State::Listening | State::Speech | State::Busy);
        let _ = I.set_text(if Active { "Couper l'écoute (Ctrl ×2)" } else { "Démarrer l'écoute (Ctrl ×2)" });
        let _ = I.set_enabled(!matches!(St, State::Loading));
    }
}
