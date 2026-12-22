// Icônes de la zone de notification : le logo en une couleur, qui porte l'état (D13, D28)
use kanto_core::State;
use tauri::image::Image;

const SIZE: usize = 32;
/// Masque alpha du logo (32 x 32), produit par tools/make-icons.py
static MASK: &[u8; SIZE * SIZE] = include_bytes!("../icons/tray.a8");

/// Logo teinté ; `Opacity` atténue l'icône pendant le chargement
fn Tint(Rgb: [u8; 3], Opacity: f32) -> Vec<u8> {
    MASK.iter().flat_map(|A| [Rgb[0], Rgb[1], Rgb[2], (*A as f32 * Opacity) as u8]).collect()
}

/// Teintes moyennes : lisibles sur une barre des tâches claire comme sombre
pub fn ForState(St: State) -> Image<'static> {
    let (Rgb, Opacity) = match St {
        State::Idle => ([0x85, 0x85, 0x85], 1.0),
        State::Loading => ([0x85, 0x85, 0x85], 0.5),
        State::Listening | State::Speech | State::Busy => ([0x1f, 0x83, 0xd6], 1.0),
        State::Error => ([0xe0, 0x3e, 0x2d], 1.0),
    };
    Image::new_owned(Tint(Rgb, Opacity), SIZE as u32, SIZE as u32)
}
