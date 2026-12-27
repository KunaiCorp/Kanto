// Notification area icons: the logo in one color, which carries the state (D13, D28)
use kanto_core::State;
use tauri::image::Image;

const SIZE: usize = 32;
/// Logo alpha mask (32 x 32), produced by tools/make-icons.py
static MASK: &[u8; SIZE * SIZE] = include_bytes!("../icons/tray.a8");

/// Tinted logo; `Opacity` dims the icon while loading
fn Tint(Rgb: [u8; 3], Opacity: f32) -> Vec<u8> {
    MASK.iter().flat_map(|A| [Rgb[0], Rgb[1], Rgb[2], (*A as f32 * Opacity) as u8]).collect()
}

/// Mid tones: readable on a light or dark taskbar
pub fn ForState(St: State) -> Image<'static> {
    let (Rgb, Opacity) = match St {
        State::Idle => ([0x85, 0x85, 0x85], 1.0),
        State::Loading => ([0x85, 0x85, 0x85], 0.5),
        State::Listening | State::Speech | State::Busy => ([0x1f, 0x83, 0xd6], 1.0),
        State::Error => ([0xe0, 0x3e, 0x2d], 1.0),
    };
    Image::new_owned(Tint(Rgb, Opacity), SIZE as u32, SIZE as u32)
}
