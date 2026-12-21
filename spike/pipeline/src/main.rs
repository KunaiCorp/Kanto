#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, dead_code, improper_ctypes)]
// Spike phase 2 Whisper_soft : pipeline en processus
//   audio (fichier rejoué en temps réel ou micro) → VAD Silero en flux → segment à chaque pause (D7)
//   → transcription finale (small, D17) + texte partiel (base, D19) → filtre, commandes (D11), mise en forme (D20)
//   → document simulé et/ou insertion dans la fenêtre au premier plan (--insert)

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}
mod audio;
mod engine;
mod insert;
mod text;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MODELS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../models");
const START_P: f32 = 0.5; // seuil d'entrée en parole
const KEEP_P: f32 = 0.35; // seuil de maintien (hystérésis)
const PREROLL_CHUNKS: usize = 10; // 320 ms conservés avant le début détecté
const TAIL_MS: usize = 200; // silence gardé après la dernière trame parlée
const MIN_SPEECH_MS: usize = 250;
const MAX_SEGMENT_S: usize = 28;

struct Args {
    File: Option<String>,
    Mic: bool,
    MicCheck: bool,
    Speed: f64,
    Model: String,
    Partial: String,
    Threads: i32,
    PThreads: i32,
    IntervalMs: u64,
    HangoverMs: usize,
    Insert: bool,
    InsertClass: Option<String>,
    Gpu: bool,
    DurationS: u64,
    MicBufferMs: u32,
    Out: Option<String>,
}

fn ParseArgs() -> Args {
    let mut A = Args { File: None, Mic: false, MicCheck: false, Speed: 1.0, Model: "small".into(), Partial: "base".into(), Threads: 8, PThreads: 4,
        IntervalMs: 1000, HangoverMs: 700, Insert: false, InsertClass: None, Gpu: false, DurationS: 120, MicBufferMs: 200, Out: None };
    let V: Vec<String> = std::env::args().skip(1).collect();
    let mut I = 0;
    let Next = |I: &mut usize| { *I += 1; V.get(*I).cloned().unwrap_or_default() };
    while I < V.len() {
        match V[I].as_str() {
            "--file" => A.File = Some(Next(&mut I)),
            "--mic" => A.Mic = true,
            "--mic-check" => A.MicCheck = true,
            "--speed" => A.Speed = Next(&mut I).parse().unwrap_or(1.0),
            "--model" => A.Model = Next(&mut I),
            "--partial" => A.Partial = Next(&mut I),
            "--threads" => A.Threads = Next(&mut I).parse().unwrap_or(8),
            "--pthreads" => A.PThreads = Next(&mut I).parse().unwrap_or(4),
            "--interval" => A.IntervalMs = Next(&mut I).parse().unwrap_or(1000),
            "--hangover" => A.HangoverMs = Next(&mut I).parse().unwrap_or(700),
            "--insert" => A.Insert = true,
            // garde-fou des tests automatiques : n'insère que si la fenêtre au premier plan a cette classe
            "--insert-class" => { A.Insert = true; A.InsertClass = Some(Next(&mut I)) }
            "--gpu" => A.Gpu = true,
            "--duration" => A.DurationS = Next(&mut I).parse().unwrap_or(120),
            "--out" => A.Out = Some(Next(&mut I)),
            "--mic-buffer" => A.MicBufferMs = Next(&mut I).parse().unwrap_or(200),
            X => { eprintln!("option inconnue : {X}"); std::process::exit(2) }
        }
        I += 1;
    }
    A
}

struct Shared {
    T0: Instant,
    Speaking: AtomicBool,
    AbortPartial: AtomicBool,
    FinalBusy: AtomicBool,
    Stop: AtomicBool,
    PartialOn: AtomicBool,
    UttId: AtomicU32,
    Buffer: Mutex<Vec<f32>>,
    Partials: Mutex<HashMap<u32, Vec<(u128, f64)>>>,
    Aborted: AtomicU32,
}

impl Shared {
    fn Ts(&self) -> String {
        format!("[{:7.2} s]", self.T0.elapsed().as_secs_f64())
    }
}

struct Job {
    Id: u32,
    Samples: Vec<f32>,
    SpeechEnd: Instant,
    StartSec: f64,
    EndSec: f64,
}

struct SegResult {
    Id: u32,
    StartSec: f64,
    EndSec: f64,
    Raw: String,
    Kept: Option<String>,
    Cmd: Option<text::Command>,
    InferMs: u128,
    LatencyMs: u128,
    NoSpeech: f32,
}

fn Esc(S: &str) -> String {
    let mut O = String::new();
    for C in S.chars() {
        match C {
            '"' => O.push_str("\\\""),
            '\\' => O.push_str("\\\\"),
            '\n' => O.push_str("\\n"),
            C if (C as u32) < 0x20 => O.push_str(&format!("\\u{:04x}", C as u32)),
            C => O.push(C),
        }
    }
    O
}

fn ModelPath(Name: &str) -> String {
    format!("{MODELS}/ggml-{Name}.bin")
}

fn MicCheck(BufferMs: u32, Seconds: u64, Load: bool) {
    let (Tx, Rx) = channel();
    let (Stream, Info) = match audio::StartMic(Tx, BufferMs) {
        Ok(V) => V,
        Err(E) => { println!("micro : ERREUR {E}"); std::process::exit(1) }
    };
    let mut Vad = engine::Vad::Load(&ModelPath("silero-v5.1.2")).unwrap();
    let mut All = Vec::new();
    let mut MaxP = 0f32;
    let T0 = Instant::now();
    // charge optionnelle : transcriptions small en boucle sur 8 threads, comme pendant une dictée
    let Busy = Arc::new(AtomicBool::new(Load));
    let B2 = Busy.clone();
    let Loader = Load.then(|| std::thread::spawn(move || {
        let E = engine::Engine::Load(&ModelPath("small"), "small", false).unwrap();
        let S = audio::ReadWav(concat!(env!("CARGO_MANIFEST_DIR"), "/../audio/phrase1.wav")).unwrap();
        let mut N = 0;
        while B2.load(SeqCst) { let _ = E.Transcribe(&S, 8, None, true); N += 1; }
        N
    }));
    while T0.elapsed() < Duration::from_secs(Seconds) {
        if let Ok(C) = Rx.recv_timeout(Duration::from_millis(500)) {
            MaxP = MaxP.max(Vad.Prob(&C));
            All.extend(C);
        }
    }
    drop(Stream);
    Busy.store(false, SeqCst);
    let NLoad = Loader.map(|h| h.join().unwrap()).unwrap_or(0);
    let Rms = (All.iter().map(|v| v * v).sum::<f32>() / All.len().max(1) as f32).sqrt();
    let Peak = All.iter().fold(0f32, |m, v| m.max(v.abs()));
    println!("micro : « {} », {} Hz, {} canal(aux), {}, tampon {} ms → {} échantillons 16 kHz en {Seconds} s (attendu {}) ; discontinuités WASAPI : {} ; charge : {} transcription(s) ; RMS {:.1} dBFS, crête {:.1} dBFS, VAD max {:.2} (rien n'est enregistré)",
        Info.Name, Info.Rate, Info.Channels, Info.Format, BufferMs, All.len(), Seconds * 16_000, audio::XRUNS.load(SeqCst), NLoad, 20.0 * Rms.max(1e-9).log10(), 20.0 * Peak.max(1e-9).log10(), MaxP);
}

fn main() {
    let A = ParseArgs();
    engine::Quiet();
    if A.MicCheck {
        MicCheck(A.MicBufferMs, if A.DurationS == 120 { 2 } else { A.DurationS }, A.Partial == "load");
        return;
    }
    if A.File.is_none() && !A.Mic {
        eprintln!("usage : pipeline (--file x.wav [--speed 1] | --mic [--duration 120]) [--model small] [--partial base|none] [--insert] [--gpu] [--out r.json]");
        std::process::exit(2);
    }

    let mut Vad = engine::Vad::Load(&ModelPath("silero-v5.1.2")).expect("VAD");
    let Final = engine::Engine::Load(&ModelPath(&A.Model), &A.Model, A.Gpu).expect("modèle final");
    let PartialEngine = if A.Partial != "none" { Some(engine::Engine::Load(&ModelPath(&A.Partial), &A.Partial, A.Gpu).expect("modèle partiel")) } else { None };
    // préchauffage : la première inférence alloue les tampons (exclue des mesures)
    let Warm: Vec<f32> = vec![0.0; 16_000 * 2];
    let _ = Final.Transcribe(&Warm, A.Threads, None, false);
    if let Some(P) = &PartialEngine { let _ = P.Transcribe(&Warm, A.PThreads, None, false); }

    let S = Arc::new(Shared {
        T0: Instant::now(), Speaking: AtomicBool::new(false), AbortPartial: AtomicBool::new(false), FinalBusy: AtomicBool::new(false),
        Stop: AtomicBool::new(false), PartialOn: AtomicBool::new(PartialEngine.is_some()), UttId: AtomicU32::new(0),
        Buffer: Mutex::new(Vec::new()), Partials: Mutex::new(HashMap::new()), Aborted: AtomicU32::new(0),
    });

    // ---- source audio
    let (Tx, Rx) = channel::<Vec<f32>>();
    let mut _Mic = None;
    let SourceDesc;
    if let Some(F) = &A.File {
        let D = audio::StartFile(F, A.Speed, Tx).expect("fichier audio");
        SourceDesc = format!("fichier {F} ({D:.1} s, ×{})", A.Speed);
    } else {
        let (St, Info) = audio::StartMic(Tx, A.MicBufferMs).expect("micro");
        SourceDesc = format!("micro « {} » {} Hz", Info.Name, Info.Rate);
        _Mic = Some(St);
    }
    println!("{} écoute : {SourceDesc} ; final {} ({} threads{}), partiel {} ; pause de fin {} ms{}",
        S.Ts(), A.Model, A.Threads, if A.Gpu { ", GPU" } else { "" }, A.Partial, A.HangoverMs, if A.Insert { " ; INSERTION dans la fenêtre au premier plan" } else { "" });

    // ---- worker final (un seul : l'ordre des insertions est garanti)
    let (JobTx, JobRx) = channel::<Job>();
    let Sf = S.clone();
    let (Threads, WantInsert, InsertClass) = (A.Threads, A.Insert, A.InsertClass.clone());
    let FinalThread = std::thread::spawn(move || {
        let mut Results: Vec<SegResult> = Vec::new();
        let mut Doc = String::new();
        let mut LastInsert: Option<(isize, usize)> = None;
        let mut LastHwnd: isize = 0;
        for J in JobRx {
            Sf.FinalBusy.store(true, SeqCst);
            let R = Final.Transcribe(&J.Samples, Threads, None, true);
            Sf.FinalBusy.store(false, SeqCst);
            let Latency = J.SpeechEnd.elapsed().as_millis();
            let Some(T) = R else { println!("{} FINAL #{} : échec de la transcription", Sf.Ts(), J.Id); continue };
            let Kept = text::Clean(&T.Text, T.NoSpeech);
            let mut Cmd = None;
            let Fg = insert::Foreground();
            let Hwnd = Fg as isize;
            let DoInsert = WantInsert && InsertClass.as_ref().map(|c| insert::ClassName(Fg) == *c).unwrap_or(true);
            if WantInsert && !DoInsert { println!("{} insertion ignorée : fenêtre « {} » ({}) hors cible", Sf.Ts(), insert::Title(Fg), insert::ClassName(Fg)); }
            if Hwnd != LastHwnd { LastInsert = None; }
            if let Some(K) = &Kept {
                let P = text::Parse(K);
                Cmd = P.Cmd.clone();
                let PrevSpace = Doc.is_empty() || Doc.ends_with(char::is_whitespace) || Hwnd != LastHwnd;
                let mut Ins = if P.Text.is_empty() { String::new() } else { text::Format(&P.Text, PrevSpace) };
                match &P.Cmd {
                    Some(text::Command::NewLine) => Ins.push('\n'),
                    Some(text::Command::Paragraph) => Ins.push_str("\n\n"),
                    _ => {}
                }
                if !Ins.is_empty() {
                    Doc.push_str(&Ins);
                    if DoInsert { insert::TypeText(&Ins); }
                    LastInsert = Some((Hwnd, Ins.chars().count()));
                    LastHwnd = Hwnd;
                }
                match &P.Cmd {
                    Some(text::Command::Undo) => {
                        if let Some((H, N)) = LastInsert.take() {
                            if H == Hwnd {
                                let Keep = Doc.chars().count().saturating_sub(N);
                                Doc = Doc.chars().take(Keep).collect();
                                if DoInsert { insert::Backspace(N); }
                                println!("{} COMMANDE efface la phrase : {N} caractère(s) supprimé(s)", Sf.Ts());
                            }
                        } else {
                            println!("{} COMMANDE efface la phrase ignorée (rien à effacer ou fenêtre changée)", Sf.Ts());
                        }
                    }
                    Some(text::Command::Stop) => { println!("{} COMMANDE fin de dictée", Sf.Ts()); Sf.Stop.store(true, SeqCst); }
                    _ => {}
                }
            }
            let Np = Sf.Partials.lock().unwrap().get(&J.Id).map(|v| v.len()).unwrap_or(0);
            println!("{} FINAL #{} [{:.2}-{:.2} s audio] {} ms d'inférence, {} ms après la fin de parole, {} partiel(s){}{} : {}",
                Sf.Ts(), J.Id, J.StartSec, J.EndSec, T.Ms, Latency, Np,
                if Kept.is_none() { " [FILTRÉ]" } else { "" },
                Cmd.as_ref().map(|c| format!(" [commande {c:?}]")).unwrap_or_default(), T.Text);
            Results.push(SegResult { Id: J.Id, StartSec: J.StartSec, EndSec: J.EndSec, Raw: T.Text, Kept, Cmd, InferMs: T.Ms, LatencyMs: Latency, NoSpeech: T.NoSpeech });
        }
        (Results, Doc)
    });

    // ---- worker partiel (D19) : base, priorité basse, interrompu dès la fin de parole
    let Sp = S.clone();
    let (PThreads, Interval) = (A.PThreads, Duration::from_millis(A.IntervalMs));
    let PartialThread = PartialEngine.map(|P| std::thread::spawn(move || {
        unsafe {
            use windows_sys::Win32::System::Threading::*;
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let mut LastId = u32::MAX;
        let mut LastAt = Instant::now();
        let mut Slow = 0;
        while !Sp.Stop.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
            if !Sp.PartialOn.load(SeqCst) || !Sp.Speaking.load(SeqCst) || Sp.FinalBusy.load(SeqCst) { continue; }
            let Id = Sp.UttId.load(SeqCst);
            if Id != LastId { LastId = Id; LastAt = Instant::now(); continue; }
            if LastAt.elapsed() < Interval { continue; }
            let Snap = Sp.Buffer.lock().unwrap().clone();
            if Snap.len() < 12_800 { continue; }
            LastAt = Instant::now();
            let Dur = Snap.len() as f64 / 16_000.0;
            match P.Transcribe(&Snap, PThreads, Some(&Sp.AbortPartial), false) {
                Some(T) => {
                    if Sp.UttId.load(SeqCst) != Id { continue; }
                    println!("{}   partiel #{Id} ({:.1} s audio, {} ms) : {}", Sp.Ts(), Dur, T.Ms, T.Text);
                    Sp.Partials.lock().unwrap().entry(Id).or_default().push((T.Ms, Dur));
                    // D19 : coupure si base dépasse 0,5 × temps réel trois fois de suite
                    if T.Ms as f64 > 0.5 * Dur * 1000.0 { Slow += 1 } else { Slow = 0 }
                    if Slow >= 3 { Sp.PartialOn.store(false, SeqCst); println!("{} texte partiel désactivé (trop lent)", Sp.Ts()); }
                }
                None => { Sp.Aborted.fetch_add(1, SeqCst); }
            }
        }
    }));

    // ---- boucle principale : VAD par trame de 32 ms
    let mut Pre: VecDeque<Vec<f32>> = VecDeque::new();
    let mut Pos: usize = 0; // échantillons reçus
    let mut StartPos = 0usize;
    let mut LastVoicePos = 0usize;
    let mut LastVoiceAt = Instant::now();
    let mut VoicedSamples = 0usize;
    let mut Silence = 0usize;
    let mut NextId = 1u32;
    let mut VadUs: Vec<u128> = Vec::new();
    let Deadline = Instant::now() + Duration::from_secs(A.DurationS);
    let Hang = A.HangoverMs * 16;

    let EndSegment = |S: &Shared, StartPos: usize, LastVoicePos: usize, LastVoiceAt: Instant, Voiced: usize, NextId: &mut u32, Pos: usize| {
        S.Speaking.store(false, SeqCst);
        S.AbortPartial.store(true, SeqCst);
        let mut B = std::mem::take(&mut *S.Buffer.lock().unwrap());
        // le tampon commence à StartPos (pré-roulement compris) : coupe le silence après la dernière parole + 200 ms
        let Keep = (LastVoicePos + TAIL_MS * 16).saturating_sub(StartPos).min(B.len());
        B.truncate(Keep);
        let Id = S.UttId.load(SeqCst);
        if Voiced >= MIN_SPEECH_MS * 16 {
            let _ = JobTx.send(Job { Id, Samples: B, SpeechEnd: LastVoiceAt, StartSec: StartPos as f64 / 16_000.0, EndSec: LastVoicePos as f64 / 16_000.0 });
        } else {
            println!("{} segment #{Id} ignoré (parole < {MIN_SPEECH_MS} ms)", S.Ts());
        }
        let _ = (NextId, Pos);
    };

    loop {
        if S.Stop.load(SeqCst) || (A.Mic && Instant::now() > Deadline) { break; }
        let C = match Rx.recv_timeout(Duration::from_millis(200)) {
            Ok(C) => C,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let T = Instant::now();
        let P = Vad.Prob(&C);
        VadUs.push(T.elapsed().as_micros());
        let Speaking = S.Speaking.load(SeqCst);
        let ChunkEnd = Pos + C.len();
        if !Speaking {
            if P >= START_P {
                let Id = NextId; NextId += 1;
                S.UttId.store(Id, SeqCst);
                S.AbortPartial.store(false, SeqCst);
                let mut B = S.Buffer.lock().unwrap();
                B.clear();
                StartPos = Pos - Pre.iter().map(|c| c.len()).sum::<usize>();
                for X in Pre.drain(..) { B.extend(X); }
                B.extend_from_slice(&C);
                drop(B);
                LastVoicePos = ChunkEnd; LastVoiceAt = Instant::now(); VoicedSamples = C.len(); Silence = 0;
                S.Speaking.store(true, SeqCst);
                println!("{} début de parole #{Id} ({:.2} s audio, p={P:.2})", S.Ts(), Pos as f64 / 16_000.0);
            } else {
                Pre.push_back(C);
                if Pre.len() > PREROLL_CHUNKS { Pre.pop_front(); }
            }
        } else {
            S.Buffer.lock().unwrap().extend_from_slice(&C);
            if P >= KEEP_P {
                LastVoicePos = ChunkEnd; LastVoiceAt = Instant::now(); VoicedSamples += C.len(); Silence = 0;
            } else {
                Silence += C.len();
            }
            let Len = ChunkEnd - StartPos;
            if Silence >= Hang || Len >= MAX_SEGMENT_S * 16_000 {
                EndSegment(&S, StartPos, LastVoicePos, LastVoiceAt, VoicedSamples, &mut NextId, Pos);
                Vad.Reset();
            }
        }
        Pos = ChunkEnd;
    }
    if S.Speaking.load(SeqCst) && !S.Stop.load(SeqCst) {
        EndSegment(&S, StartPos, LastVoicePos, LastVoiceAt, VoicedSamples, &mut NextId, Pos);
    }
    drop(JobTx);
    let (Results, Doc) = FinalThread.join().unwrap();
    S.Stop.store(true, SeqCst);
    if let Some(P) = PartialThread { let _ = P.join(); }

    // ---- synthèse
    let Kept: Vec<&SegResult> = Results.iter().filter(|r| r.Kept.is_some()).collect();
    let Avg = |V: &[u128]| if V.is_empty() { 0.0 } else { V.iter().sum::<u128>() as f64 / V.len() as f64 };
    let Lat: Vec<u128> = Kept.iter().map(|r| r.LatencyMs).collect();
    let Inf: Vec<u128> = Kept.iter().map(|r| r.InferMs).collect();
    let Parts = S.Partials.lock().unwrap();
    let PMs: Vec<u128> = Parts.values().flatten().map(|p| p.0).collect();
    VadUs.sort();
    println!("\n=== Synthèse ===");
    println!("segments : {} transcrits, {} filtrés ; latence après fin de parole : moy {:.0} ms, max {} ms ; inférence finale moy {:.0} ms",
        Kept.len(), Results.len() - Kept.len(), Avg(&Lat), Lat.iter().max().unwrap_or(&0), Avg(&Inf));
    if A.Mic { println!("micro : {} discontinuité(s) WASAPI (paquets perdus)", audio::XRUNS.load(SeqCst)); }
    println!("partiels : {} affichés (moy {:.0} ms), {} interrompus ; VAD : {:.0} µs par trame de 32 ms (p99 {} µs)",
        PMs.len(), Avg(&PMs), S.Aborted.load(SeqCst), Avg(&VadUs), VadUs.get(VadUs.len() * 99 / 100).unwrap_or(&0));
    println!("--- document produit ---\n{Doc}\n------------------------");

    if let Some(O) = &A.Out {
        let mut J = format!("{{\n \"source\": \"{}\", \"model\": \"{}\", \"partial\": \"{}\", \"threads\": {}, \"gpu\": {}, \"hangover_ms\": {},\n \"vad_us_avg\": {:.0}, \"partials_aborted\": {},\n \"document\": \"{}\",\n \"segments\": [\n",
            Esc(&SourceDesc), A.Model, A.Partial, A.Threads, A.Gpu, A.HangoverMs, Avg(&VadUs), S.Aborted.load(SeqCst), Esc(&Doc));
        for (I, R) in Results.iter().enumerate() {
            let P = Parts.get(&R.Id).cloned().unwrap_or_default();
            J += &format!("  {{\"id\": {}, \"start\": {:.2}, \"end\": {:.2}, \"raw\": \"{}\", \"kept\": {}, \"cmd\": {}, \"infer_ms\": {}, \"latency_ms\": {}, \"no_speech\": {:.3}, \"partials_ms\": [{}]}}{}\n",
                R.Id, R.StartSec, R.EndSec, Esc(&R.Raw), R.Kept.as_ref().map(|k| format!("\"{}\"", Esc(k))).unwrap_or("null".into()),
                R.Cmd.as_ref().map(|c| format!("\"{c:?}\"")).unwrap_or("null".into()), R.InferMs, R.LatencyMs, R.NoSpeech,
                P.iter().map(|p| p.0.to_string()).collect::<Vec<_>>().join(", "), if I + 1 < Results.len() { "," } else { "" });
        }
        J += " ]\n}\n";
        std::fs::write(O, J).expect("écriture du rapport");
        println!("rapport : {O}");
    }
    let _ = insert::Title(insert::Foreground());
}
