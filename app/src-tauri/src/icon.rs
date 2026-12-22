// Icônes de la zone de notification dessinées à la volée (D13 : la couleur porte l'état)
use tauri::image::Image;
use kanto_core::State;

fn SegDist(Px: f32, Py: f32, Ax: f32, Ay: f32, Bx: f32, By: f32) -> f32 {
    let (Dx, Dy) = (Bx - Ax, By - Ay);
    let T = (((Px - Ax) * Dx + (Py - Ay) * Dy) / (Dx * Dx + Dy * Dy).max(1e-6)).clamp(0.0, 1.0);
    ((Px - Ax - T * Dx).powi(2) + (Py - Ay - T * Dy).powi(2)).sqrt()
}

/// Pastille de couleur + micro blanc (barré si `Slash`), anticrénelée par champs de distance
pub fn Draw(Size: u32, Rgb: [u8; 3], Slash: bool) -> Vec<u8> {
    let S = Size as f32;
    let mut Out = vec![0u8; (Size * Size * 4) as usize];
    let Cov = |D: f32| (0.5 - D * S).clamp(0.0, 1.0);
    for Y in 0..Size {
        for X in 0..Size {
            let (Px, Py) = ((X as f32 + 0.5) / S, (Y as f32 + 0.5) / S);
            let Disc = Cov(((Px - 0.5).powi(2) + (Py - 0.5).powi(2)).sqrt() - 0.48);
            let Head = Cov(SegDist(Px, Py, 0.5, 0.30, 0.5, 0.46) - 0.10);
            let R = ((Px - 0.5).powi(2) + (Py - 0.47).powi(2)).sqrt();
            let Arc = if Py > 0.47 { Cov((R - 0.19).abs() - 0.035) } else { 0.0 };
            let Stem = Cov(SegDist(Px, Py, 0.5, 0.66, 0.5, 0.78) - 0.035);
            let Foot = Cov(SegDist(Px, Py, 0.40, 0.79, 0.60, 0.79) - 0.035);
            let mut Glyph = Head.max(Arc).max(Stem).max(Foot);
            if Slash {
                let Line = Cov(SegDist(Px, Py, 0.25, 0.25, 0.75, 0.80) - 0.04);
                let Gap = Cov(SegDist(Px, Py, 0.25, 0.25, 0.75, 0.80) - 0.09);
                Glyph = (Glyph * (1.0 - Gap)).max(Line);
            }
            let I = ((Y * Size + X) * 4) as usize;
            for C in 0..3 {
                Out[I + C] = (Rgb[C] as f32 * (1.0 - Glyph) + 255.0 * Glyph) as u8;
            }
            Out[I + 3] = (Disc * 255.0) as u8;
        }
    }
    Out
}

pub fn ForState(St: State) -> Image<'static> {
    let (Rgb, Slash) = match St {
        State::Idle => ([0x6e, 0x6e, 0x6e], true),
        State::Loading => ([0x6e, 0x6e, 0x6e], false),
        State::Listening | State::Speech | State::Busy => ([0x00, 0x67, 0xc0], false),
        State::Error => ([0xc4, 0x2b, 0x1c], true),
    };
    Image::new_owned(Draw(32, Rgb, Slash), 32, 32)
}
