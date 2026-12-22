// Son de début d'écoute (sound\on.mp3, embarqué) : décodé une fois, mis au volume des réglages,
// puis joué par PlaySound sur la sortie par défaut de Windows.
use std::sync::OnceLock;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::io::MediaSourceStream;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

struct Pcm {
    Samples: Vec<i16>,
    Channels: u16,
    Rate: u32,
}

fn Decode(Bytes: &'static [u8]) -> Option<Pcm> {
    let Stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(Bytes)), Default::default());
    let mut Format = symphonia::default::get_probe()
        .format(&Default::default(), Stream, &Default::default(), &Default::default())
        .ok()?
        .format;
    let mut Decoder = symphonia::default::get_codecs()
        .make(&Format.default_track()?.codec_params, &Default::default())
        .ok()?;
    let mut Out = Pcm { Samples: Vec::new(), Channels: 0, Rate: 0 };
    // fin de fichier = erreur de next_packet
    while let Ok(Packet) = Format.next_packet() {
        let Ok(Decoded) = Decoder.decode(&Packet) else { continue };
        let Spec = *Decoded.spec();
        let mut Buf = SampleBuffer::<i16>::new(Decoded.capacity() as u64, Spec);
        Buf.copy_interleaved_ref(Decoded);
        Out.Samples.extend_from_slice(Buf.samples());
        Out.Channels = Spec.channels.count() as u16;
        Out.Rate = Spec.rate;
    }
    (!Out.Samples.is_empty()).then_some(Out)
}

/// WAV PCM 16 bits en mémoire, amplitude multipliée par `Gain`
fn Wav(P: &Pcm, Gain: f32) -> Vec<u8> {
    let Data = (P.Samples.len() * 2) as u32;
    let Block = P.Channels * 2;
    let mut W = Vec::with_capacity(44 + Data as usize);
    W.extend_from_slice(b"RIFF");
    W.extend_from_slice(&(36 + Data).to_le_bytes());
    W.extend_from_slice(b"WAVEfmt ");
    W.extend_from_slice(&16u32.to_le_bytes());
    W.extend_from_slice(&1u16.to_le_bytes());
    W.extend_from_slice(&P.Channels.to_le_bytes());
    W.extend_from_slice(&P.Rate.to_le_bytes());
    W.extend_from_slice(&(P.Rate * Block as u32).to_le_bytes());
    W.extend_from_slice(&Block.to_le_bytes());
    W.extend_from_slice(&16u16.to_le_bytes());
    W.extend_from_slice(b"data");
    W.extend_from_slice(&Data.to_le_bytes());
    for S in &P.Samples {
        W.extend_from_slice(&((*S as f32 * Gain) as i16).to_le_bytes());
    }
    W
}

fn On() -> Option<&'static Pcm> {
    static ON: OnceLock<Option<Pcm>> = OnceLock::new();
    ON.get_or_init(|| Decode(include_bytes!("../../../sound/on.mp3"))).as_ref()
}

/// Durée pendant laquelle le micro doit être ignoré : partie audible du son (il est transcrit « Yeah » sinon)
/// + délai de la sortie audio
pub fn MuteMs(Volume: u32) -> u32 {
    let Some(P) = On().filter(|_| Volume > 0) else { return 0 };
    let Peak = P.Samples.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    let Last = P.Samples.iter().rposition(|v| v.unsigned_abs() > Peak / 50).unwrap_or(0);
    (Last / P.Channels as usize * 1000 / P.Rate as usize) as u32 + 250
}

/// `Volume` : 0 (muet) à 100 ; courbe quadratique, plus proche de la sensation d'écoute
pub fn Play(Volume: u32) {
    if Volume == 0 {
        return;
    }
    std::thread::spawn(move || {
        let Some(P) = On() else { return eprintln!("son illisible") };
        let Gain = (Volume.min(100) as f32 / 100.0).powi(2);
        let W = Wav(P, Gain);
        // SND_SYNC sur un thread dédié : le tampon vit jusqu'à la fin ; un nouveau son coupe le précédent
        unsafe { PlaySoundW(W.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn EmbeddedSoundDecodes() {
        assert!((300..2000).contains(&MuteMs(60)));
        assert_eq!(MuteMs(0), 0);
        if let Ok(Path) = std::env::var("TMP_DUMP") {
            std::fs::write(Path, Wav(On().unwrap(), 0.36)).unwrap();
        }
    }
}
