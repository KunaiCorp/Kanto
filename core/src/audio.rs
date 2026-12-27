// Audio sources: default microphone (WASAPI via cpal) or a WAV file replayed in real time (tests)
// Common output: blocks of 512 f32 samples, 16 kHz mono
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const CHUNK: usize = 512;
pub const RATE: u32 = 16_000;

/// WASAPI discontinuities (lost packets) after the first second
pub static XRUNS: AtomicU32 = AtomicU32::new(0);

/// Simple resampler: one-pole low-pass + linear interpolation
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
    let mut R = hound::WavReader::open(Path).map_err(|e| format!("{Path}: {e}"))?;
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

/// Replays a file at real-time pace, followed by 2 s of silence; closes the channel at the end
pub fn StartFile(Path: &str, Tx: Sender<Vec<f32>>) -> Result<(), String> {
    let mut S = ReadWav(Path)?;
    S.extend(std::iter::repeat(0.0).take(2 * RATE as usize));
    std::thread::spawn(move || {
        let T0 = Instant::now();
        for (I, C) in S.chunks(CHUNK).enumerate() {
            let Due = Duration::from_secs_f64(((I + 1) * CHUNK) as f64 / RATE as f64);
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
    Ok(())
}

pub struct MicInfo {
    pub Name: String,
    pub Rate: u32,
}

fn DeviceName(D: &cpal::Device) -> String {
    D.description().map(|d| format!("{d}")).unwrap_or_else(|_| "?".into())
}

/// Names of the available audio inputs (for the settings)
pub fn ListMics() -> Vec<String> {
    cpal::default_host().input_devices().map(|it| it.map(|d| DeviceName(&d)).collect()).unwrap_or_default()
}

/// Microphone `Name` (or the default one if absent / not found). The stream is not Send: create and drop it on the same thread.
pub fn StartMic(Tx: Sender<Vec<f32>>, BufferMs: u32, Name: Option<&str>) -> Result<(cpal::Stream, MicInfo), String> {
    let Host = cpal::default_host();
    let Chosen = Name.and_then(|n| Host.input_devices().ok()?.find(|d| DeviceName(d) == n));
    let Dev = match Chosen { Some(D) => D, None => Host.default_input_device().ok_or(crate::Tr!("aucun micro par défaut", "no default microphone"))? };
    let Name = DeviceName(&Dev);
    let Cfg = Dev.default_input_config().map_err(|e| e.to_string())?;
    let Info = MicInfo { Name, Rate: Cfg.sample_rate() };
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
        // the Realtek driver flags the 1st packet after Start as discontinuous (no sample missing)
        if Started.elapsed() < Duration::from_secs(1) { return; }
        let N = XRUNS.fetch_add(1, Ordering::SeqCst) + 1;
        if N == 1 || N % 50 == 0 { eprintln!("microphone: {e} (total {N})"); }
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
        F => return Err(crate::TrF!("format micro non géré : {:?}", "unsupported microphone format: {:?}", F)),
    }.map_err(|e| e.to_string())?;
    Stream.play().map_err(|e| e.to_string())?;
    Ok((Stream, Info))
}
