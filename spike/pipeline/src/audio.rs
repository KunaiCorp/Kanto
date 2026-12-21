// Sources audio : fichier WAV rejoué en temps réel, ou micro par défaut (WASAPI via cpal)
// Sortie commune : blocs de 512 échantillons f32, 16 kHz mono
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const CHUNK: usize = 512;
/// Discontinuités signalées par WASAPI (paquets perdus) depuis le démarrage
pub static XRUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub const RATE: u32 = 16_000;

/// Rééchantillonneur simple : passe-bas un pôle + interpolation linéaire (suffisant pour le spike)
pub struct Resampler {
    Ratio: f64,
    Pos: f64,
    Buf: Vec<f32>,
    Lp: f32,
    Alpha: f32,
}

impl Resampler {
    pub fn new(InRate: u32) -> Self {
        let Fc = 7_000.0f32;
        let Alpha = if InRate > RATE { 1.0 - (-2.0 * std::f32::consts::PI * Fc / InRate as f32).exp() } else { 1.0 };
        Self { Ratio: InRate as f64 / RATE as f64, Pos: 0.0, Buf: Vec::new(), Lp: 0.0, Alpha }
    }
    pub fn Push(&mut self, Input: &[f32], Out: &mut Vec<f32>) {
        for X in Input {
            self.Lp += self.Alpha * (X - self.Lp);
            self.Buf.push(self.Lp);
        }
        while self.Pos + 1.0 < self.Buf.len() as f64 {
            let I = self.Pos as usize;
            let F = (self.Pos - I as f64) as f32;
            Out.push(self.Buf[I] * (1.0 - F) + self.Buf[I + 1] * F);
            self.Pos += self.Ratio;
        }
        let Drop = (self.Pos as usize).min(self.Buf.len());
        self.Buf.drain(..Drop);
        self.Pos -= Drop as f64;
    }
}

pub fn ReadWav(Path: &str) -> Result<Vec<f32>, String> {
    let mut R = hound::WavReader::open(Path).map_err(|e| format!("{Path} : {e}"))?;
    let S = R.spec();
    let Raw: Vec<f32> = match S.sample_format {
        hound::SampleFormat::Int => R.samples::<i32>().map(|v| v.unwrap_or(0) as f32 / (1i64 << (S.bits_per_sample - 1)) as f32).collect(),
        hound::SampleFormat::Float => R.samples::<f32>().map(|v| v.unwrap_or(0.0)).collect(),
    };
    let Ch = S.channels as usize;
    let Mono: Vec<f32> = Raw.chunks(Ch).map(|c| c.iter().sum::<f32>() / Ch as f32).collect();
    if S.sample_rate == RATE {
        return Ok(Mono);
    }
    let mut Rs = Resampler::new(S.sample_rate);
    let mut Out = Vec::new();
    Rs.Push(&Mono, &mut Out);
    Ok(Out)
}

/// Rejoue un fichier au rythme du temps réel (× Speed), suivi de 2 s de silence ; ferme le canal à la fin
pub fn StartFile(Path: &str, Speed: f64, Tx: Sender<Vec<f32>>) -> Result<f64, String> {
    let mut S = ReadWav(Path)?;
    let Dur = S.len() as f64 / RATE as f64;
    S.extend(std::iter::repeat(0.0).take(2 * RATE as usize));
    std::thread::spawn(move || {
        let T0 = Instant::now();
        for (I, C) in S.chunks(CHUNK).enumerate() {
            let Due = Duration::from_secs_f64(((I + 1) * CHUNK) as f64 / RATE as f64 / Speed);
            if let Some(W) = Due.checked_sub(T0.elapsed()) {
                std::thread::sleep(W);
            }
            let mut V = C.to_vec();
            V.resize(CHUNK, 0.0);
            if Tx.send(V).is_err() {
                return;
            }
        }
    });
    Ok(Dur)
}

pub struct MicInfo {
    pub Name: String,
    pub Rate: u32,
    pub Channels: u16,
    pub Format: String,
}

/// Micro par défaut ; le flux doit rester vivant (garder la valeur renvoyée)
/// `BufferMs` : taille du tampon circulaire WASAPI (0 = défaut cpal, quelques ms : la moindre
/// latence d'ordonnancement fait perdre des paquets quand whisper occupe tous les cœurs)
pub fn StartMic(Tx: Sender<Vec<f32>>, BufferMs: u32) -> Result<(cpal::Stream, MicInfo), String> {
    let Host = cpal::default_host();
    let Dev = Host.default_input_device().ok_or("aucun micro par défaut")?;
    let Name = Dev.description().map(|d| format!("{d}")).unwrap_or_else(|_| "?".into());
    let Cfg = Dev.default_input_config().map_err(|e| e.to_string())?;
    let Info = MicInfo { Name, Rate: Cfg.sample_rate(), Channels: Cfg.channels(), Format: format!("{:?}", Cfg.sample_format()) };
    let Ch = Cfg.channels() as usize;
    let mut Rs = Resampler::new(Info.Rate);
    let mut Pending: Vec<f32> = Vec::new();
    let mut Push = move |Mono: &[f32]| {
        Rs.Push(Mono, &mut Pending);
        while Pending.len() >= CHUNK {
            let C: Vec<f32> = Pending.drain(..CHUNK).collect();
            let _ = Tx.send(C);
        }
    };
    let Started = Instant::now();
    let OnErr = move |e: cpal::Error| {
        // le pilote Realtek marque toujours le 1er paquet après Start comme discontinu (mesuré : 1 fois par
        // ouverture, avec ou sans charge, aucun échantillon manquant) : ignoré pendant la première seconde
        if Started.elapsed() < Duration::from_secs(1) { return; }
        let N = XRUNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        // une ligne pour la 1re, puis toutes les 50 : pas d'inondation de la console
        if N == 1 || N % 50 == 0 { eprintln!("micro : {e} (total {N})"); }
    };
    let mut Sc: cpal::StreamConfig = Cfg.clone().into();
    if BufferMs > 0 {
        Sc.buffer_size = cpal::BufferSize::Fixed(Info.Rate * BufferMs / 1000);
    }
    let Stream = match Cfg.sample_format() {
        cpal::SampleFormat::F32 => Dev.build_input_stream(Sc, move |D: &[f32], _: &_| {
            let M: Vec<f32> = D.chunks(Ch).map(|c| c.iter().sum::<f32>() / Ch as f32).collect();
            Push(&M);
        }, OnErr, None),
        cpal::SampleFormat::I16 => Dev.build_input_stream(Sc, move |D: &[i16], _: &_| {
            let M: Vec<f32> = D.chunks(Ch).map(|c| c.iter().map(|v| *v as f32 / 32768.0).sum::<f32>() / Ch as f32).collect();
            Push(&M);
        }, OnErr, None),
        F => return Err(format!("format micro non géré : {F:?}")),
    }.map_err(|e| e.to_string())?;
    Stream.play().map_err(|e| e.to_string())?;
    Ok((Stream, Info))
}
