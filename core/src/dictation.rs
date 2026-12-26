// Moteur de dictée mains libres (D4, D7) : micro → VAD Silero en flux → segment à chaque pause
// → transcription finale (D17) + texte partiel (D19) → filtre, commandes (D21), mise en forme (D20) → insertion
//
// Threads : « session » (VAD, possède le flux micro), « final » (small, ordre des insertions garanti),
// « partial » (base, ou Parakeet quand il est le modèle principal ; priorité basse, interrompu à la fin de parole).
use crate::{audio, engine, insert, text};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const START_P: f32 = 0.5; // entrée en parole
const KEEP_P: f32 = 0.35; // maintien (hystérésis)
const PREROLL_CHUNKS: usize = 10; // 320 ms avant le début détecté
const TAIL_MS: usize = 200; // silence conservé après la dernière trame parlée
const MIN_SPEECH_MS: usize = 250;
const MAX_SEGMENT_S: usize = 28;
/// début d'écoute ignoré, en ms : l'application y joue son signal, que le micro entend
pub static MUTE_MS: AtomicU32 = AtomicU32::new(0);
const VAD_MODEL: &str = "silero-v5.1.2";

#[derive(Clone, Debug)]
pub struct Config {
    pub ModelsDir: PathBuf,
    pub Model: String,
    pub PartialModel: Option<String>,
    pub Threads: i32,
    pub PartialThreads: i32,
    pub HangoverMs: usize,
    pub PartialIntervalMs: u64,
    pub MicBufferMs: u32,
    /// None = micro par défaut
    pub MicName: Option<String>,
    /// « à la ligne » = Maj+Entrée
    pub NewLineShift: bool,
    /// None = processeur, Some(n) = GPU n (D18)
    pub Gpu: Option<i32>,
    /// false : n'insère rien (affichage seul)
    pub Insert: bool,
    /// garde-fou des tests : n'insère que dans les fenêtres de cette classe
    pub InsertClass: Option<String>,
    /// tests : rejoue ce WAV au lieu du micro
    pub FileSource: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        let Threads = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4);
        Self {
            ModelsDir: crate::settings::DefaultModelsDir(),
            Model: crate::models::DEFAULT_KEY.into(),
            PartialModel: Some(crate::models::PartialKey(crate::models::DEFAULT_KEY).into()),
            Threads,
            PartialThreads: (Threads / 2).max(1),
            HangoverMs: 700,
            PartialIntervalMs: 1000,
            MicBufferMs: 200,
            MicName: None,
            NewLineShift: false,
            Gpu: None,
            Insert: true,
            InsertClass: None,
            FileSource: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Loading,
    Idle,
    Listening,
    Speech,
    Busy,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    State { State: State, Detail: Option<String> },
    Level { Level: f32 },
    Partial { Id: u32, Text: String },
    Final { Id: u32, Text: String, Method: insert::Method, Command: Option<String>, LatencyMs: u64, InferMs: u64, Target: String },
    Error { Message: String },
}

pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

enum Ctl {
    Start,
    Shutdown,
    /// Flush : transcrire la phrase en cours (arrêt manuel) ou la jeter (« fin de dictée »)
    Stop { Flush: bool },
}

struct Shared {
    Shutdown: AtomicBool,
    Active: AtomicBool,
    Ready: AtomicBool,
    Speaking: AtomicBool,
    AbortPartial: AtomicBool,
    FinalBusy: AtomicBool,
    PartialOn: AtomicBool,
    UttId: AtomicU32,
    Buffer: Mutex<Vec<f32>>,
}

struct Job {
    Id: u32,
    Samples: Vec<f32>,
    SpeechEnd: Instant,
}

pub struct Dictation {
    S: Arc<Shared>,
    Tx: Sender<Ctl>,
}

impl Dictation {
    /// Charge les modèles en arrière-plan (événement State Loading puis Idle ou Error)
    pub fn Spawn(Cfg: Config, Sink: Sink) -> Dictation {
        let S = Arc::new(Shared {
            Shutdown: AtomicBool::new(false),
            Active: AtomicBool::new(false), Ready: AtomicBool::new(false), Speaking: AtomicBool::new(false),
            AbortPartial: AtomicBool::new(false), FinalBusy: AtomicBool::new(false), PartialOn: AtomicBool::new(false),
            UttId: AtomicU32::new(0), Buffer: Mutex::new(Vec::new()),
        });
        let (Tx, Rx) = channel::<Ctl>();
        let (S2, Tx2) = (S.clone(), Tx.clone());
        std::thread::Builder::new().name("session".into()).spawn(move || SessionThread(Cfg, Sink, S2, Rx, Tx2)).unwrap();
        Dictation { S, Tx }
    }

    pub fn Start(&self) { let _ = self.Tx.send(Ctl::Start); }
    pub fn Stop(&self) { let _ = self.Tx.send(Ctl::Stop { Flush: true }); }
    pub fn IsActive(&self) -> bool { self.S.Active.load(SeqCst) }
    pub fn IsReady(&self) -> bool { self.S.Ready.load(SeqCst) }
    pub fn Toggle(&self) { if self.IsActive() { self.Stop() } else { self.Start() } }
}

impl Drop for Dictation {
    /// Arrête la session et libère les modèles (rechargement après changement de réglages)
    fn drop(&mut self) {
        self.S.Shutdown.store(true, SeqCst);
        let _ = self.Tx.send(Ctl::Shutdown);
    }
}

fn ModelPath(Cfg: &Config, Name: &str) -> String {
    Cfg.ModelsDir.join(format!("ggml-{Name}.bin")).to_string_lossy().into_owned()
}

fn SessionThread(Cfg: Config, Sink: Sink, S: Arc<Shared>, Rx: Receiver<Ctl>, SelfTx: Sender<Ctl>) {
    engine::Quiet();
    Sink(Event::State { State: State::Loading, Detail: Some(format!("{} + {}", Cfg.Model, Cfg.PartialModel.clone().unwrap_or("-".into()))) });
    let Loaded = (|| -> Result<_, String> {
        let Vad = engine::Vad::Load(&ModelPath(&Cfg, VAD_MODEL))?;
        let Final = engine::Engine::Load(&ModelPath(&Cfg, &Cfg.Model), &Cfg.Model, Cfg.Gpu)?;
        let Partial = match &Cfg.PartialModel {
            Some(P) => Some(match Final.Fork().filter(|_| *P == Cfg.Model) {
                Some(E) => E,
                None => engine::Engine::Load(&ModelPath(&Cfg, P), P, Cfg.Gpu)?,
            }),
            None => None,
        };
        // préchauffage : la 1re inférence alloue les tampons
        let Warm = vec![0.0f32; 32_000];
        let _ = Final.Transcribe(&Warm, Cfg.Threads, None, false);
        if let Some(P) = &Partial { let _ = P.Transcribe(&Warm, Cfg.PartialThreads, None, false); }
        Ok((Vad, Final, Partial))
    })();
    let (mut Vad, Final, Partial) = match Loaded {
        Ok(V) => V,
        Err(E) => {
            Sink(Event::Error { Message: format!("Modèles introuvables ({E}). Dossier : {}", Cfg.ModelsDir.display()) });
            Sink(Event::State { State: State::Error, Detail: Some(E) });
            return;
        }
    };
    S.PartialOn.store(Partial.is_some(), SeqCst);

    let (JobTx, JobRx) = channel::<Job>();
    {
        let (Cfg, Sink, S, StopTx) = (Cfg.clone(), Sink.clone(), S.clone(), SelfTx.clone());
        std::thread::Builder::new().name("final".into()).spawn(move || FinalThread(Cfg, Sink, S, Final, JobRx, StopTx)).unwrap();
    }
    if let Some(P) = Partial {
        let (Cfg, Sink, S) = (Cfg.clone(), Sink.clone(), S.clone());
        std::thread::Builder::new().name("partial".into()).spawn(move || PartialThread(Cfg, Sink, S, P)).unwrap();
    }
    S.Ready.store(true, SeqCst);
    Sink(Event::State { State: State::Idle, Detail: None });

    while let Ok(C) = Rx.recv() {
        match C {
            Ctl::Start => { if RunSession(&Cfg, &Sink, &S, &mut Vad, &Rx, &JobTx) { break; } }
            Ctl::Shutdown => break,
            Ctl::Stop { .. } => {}
        }
        if S.Shutdown.load(SeqCst) { break; }
    }
    // JobTx libéré ici : le thread final se termine, le thread partiel voit Shutdown
}

/// Renvoie true si l'arrêt complet du moteur a été demandé pendant la session
fn RunSession(Cfg: &Config, Sink: &Sink, S: &Arc<Shared>, Vad: &mut engine::Vad, Rx: &Receiver<Ctl>, JobTx: &Sender<Job>) -> bool {
    let (ATx, ARx) = channel::<Vec<f32>>();
    let _Mic; // le flux micro vit jusqu'à la fin de la session (non Send : créé sur ce thread)
    if let Some(F) = &Cfg.FileSource {
        if let Err(E) = audio::StartFile(F, ATx) { Sink(Event::Error { Message: E }); return false; }
        _Mic = None;
    } else {
        match audio::StartMic(ATx, Cfg.MicBufferMs, Cfg.MicName.as_deref()) {
            Ok((St, _Info)) => _Mic = Some(St),
            Err(E) => {
                Sink(Event::Error { Message: format!("Micro : {E}") });
                Sink(Event::State { State: State::Idle, Detail: None });
                return false;
            }
        }
    }
    S.Active.store(true, SeqCst);
    Vad.Reset();
    Sink(Event::State { State: State::Listening, Detail: None });

    let mut Pre: VecDeque<Vec<f32>> = VecDeque::new();
    let (mut Pos, mut StartPos, mut LastVoicePos, mut Voiced, mut Silence) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut LastVoiceAt = Instant::now();
    let mut LevelAcc = (0f32, 0usize);
    let Hang = Cfg.HangoverMs * 16;
    let mut Flush = true;
    let mut Quit = false;

    let EndSegment = |S: &Shared, StartPos: usize, LastVoicePos: usize, LastVoiceAt: Instant, Voiced: usize| -> bool {
        S.Speaking.store(false, SeqCst);
        S.AbortPartial.store(true, SeqCst);
        let mut B = std::mem::take(&mut *S.Buffer.lock().unwrap());
        B.truncate((LastVoicePos + TAIL_MS * 16).saturating_sub(StartPos).min(B.len()));
        if Voiced >= MIN_SPEECH_MS * 16 {
            let _ = JobTx.send(Job { Id: S.UttId.load(SeqCst), Samples: B, SpeechEnd: LastVoiceAt });
            true
        } else {
            false
        }
    };

    loop {
        match Rx.try_recv() {
            Ok(Ctl::Stop { Flush: F }) => { Flush = F; break; }
            Ok(Ctl::Shutdown) => { Flush = false; Quit = true; break; }
            Ok(Ctl::Start) => {}
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }
        let C = match ARx.recv_timeout(Duration::from_millis(50)) {
            Ok(C) => C,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break, // fin du fichier de test
        };
        // niveau micro pour le HUD, toutes les 64 ms
        LevelAcc.0 += C.iter().map(|v| v * v).sum::<f32>();
        LevelAcc.1 += C.len();
        if LevelAcc.1 >= 1024 {
            let Db = 10.0 * (LevelAcc.0 / LevelAcc.1 as f32).max(1e-10).log10();
            Sink(Event::Level { Level: ((Db + 60.0) / 50.0).clamp(0.0, 1.0) });
            LevelAcc = (0.0, 0);
        }
        let ChunkEnd = Pos + C.len();
        if Pos < MUTE_MS.load(SeqCst) as usize * 16 {
            Pos = ChunkEnd;
            continue;
        }
        let P = Vad.Prob(&C);
        if !S.Speaking.load(SeqCst) {
            if P >= START_P {
                S.UttId.fetch_add(1, SeqCst);
                S.AbortPartial.store(false, SeqCst);
                let mut B = S.Buffer.lock().unwrap();
                B.clear();
                StartPos = Pos - Pre.iter().map(|c| c.len()).sum::<usize>();
                for X in Pre.drain(..) { B.extend(X); }
                B.extend_from_slice(&C);
                drop(B);
                LastVoicePos = ChunkEnd; LastVoiceAt = Instant::now(); Voiced = C.len(); Silence = 0;
                S.Speaking.store(true, SeqCst);
                Sink(Event::State { State: State::Speech, Detail: None });
            } else {
                Pre.push_back(C);
                if Pre.len() > PREROLL_CHUNKS { Pre.pop_front(); }
            }
        } else {
            S.Buffer.lock().unwrap().extend_from_slice(&C);
            if P >= KEEP_P {
                LastVoicePos = ChunkEnd; LastVoiceAt = Instant::now(); Voiced += C.len(); Silence = 0;
            } else {
                Silence += C.len();
            }
            if Silence >= Hang || ChunkEnd - StartPos >= MAX_SEGMENT_S * 16_000 {
                let Sent = EndSegment(S, StartPos, LastVoicePos, LastVoiceAt, Voiced);
                Vad.Reset();
                Sink(Event::State { State: if Sent { State::Busy } else { State::Listening }, Detail: None });
            }
        }
        Pos = ChunkEnd;
    }
    if S.Speaking.load(SeqCst) {
        if Flush {
            EndSegment(S, StartPos, LastVoicePos, LastVoiceAt, Voiced);
        } else {
            S.Speaking.store(false, SeqCst);
            S.AbortPartial.store(true, SeqCst);
            S.Buffer.lock().unwrap().clear();
        }
    }
    S.Active.store(false, SeqCst);
    if !Quit { Sink(Event::State { State: State::Idle, Detail: None }); }
    Quit
}

fn FinalThread(Cfg: Config, Sink: Sink, S: Arc<Shared>, Final: engine::Engine, JobRx: Receiver<Job>, StopTx: Sender<Ctl>) {
    let mut LastInsert: Option<(isize, usize)> = None;
    let mut LastHwnd: isize = 0;
    let mut LastEndsWithSpace = true;
    for J in JobRx {
        S.FinalBusy.store(true, SeqCst);
        let Dur = J.Samples.len() as f32 / 16_000.0;
        let mut R = Final.Transcribe(&J.Samples, Cfg.Threads, None, true);
        // sortie vide ou faite seulement de points (« ... ») alors que le VAD a entendu de la parole : whisper a
        // décroché (vu en test réel). 2e tentative avec le contexte audio complet avant d'abandonner la phrase.
        let mut Retry = String::new();
        if let Some(T) = &R {
            if text::IsPunctOnly(&T.Text) && Dur >= 0.8 && T.NoSpeech < 0.6 {
                if let Some(T2) = Final.TranscribeCtx(&J.Samples, Cfg.Threads, None, true, true) {
                    Retry = format!(" | 2e essai ctx 1500 ({} ms) : {:?}", T2.Ms, T2.Text);
                    let Ms = T.Ms + T2.Ms;
                    R = Some(engine::Transcript { Ms, ..T2 });
                }
            }
        }
        S.FinalBusy.store(false, SeqCst);
        if let Some(T) = &R {
            crate::journal::Write(&format!("#{} {:.1} s, no_speech {:.2}, {} ms : {:?}{Retry}", J.Id, Dur, T.NoSpeech, T.Ms, T.Text));
        }
        let Latency = J.SpeechEnd.elapsed().as_millis() as u64;
        let Back = |S: &Shared| if S.Active.load(SeqCst) && !S.Speaking.load(SeqCst) { Sink(Event::State { State: State::Listening, Detail: None }) };
        let Some(T) = R else {
            Sink(Event::Error { Message: "Échec de la transcription".into() });
            Back(&S);
            continue;
        };
        let Fg = insert::Foreground();
        let Hwnd = Fg as isize;
        let Target = insert::Title(Fg);
        if Hwnd != LastHwnd { LastInsert = None; LastEndsWithSpace = true; }
        let Allowed = Cfg.Insert && Cfg.InsertClass.as_ref().map(|c| insert::ClassName(Fg) == *c).unwrap_or(true);

        let mut Method = insert::Method::Skipped;
        let mut Command = None;
        let mut Shown = String::new();
        // texte des blocs personnalisés absent du journal
        let mut Logged = None;
        let Vocab = text::CurrentVocabulary();
        let Cleaned = text::Clean(&T.Text, T.NoSpeech).map(|K| Vocab.Apply(&K)).filter(|K| !text::IsPunctOnly(K));
        if let Some(K) = Cleaned {
            let P = text::Parse(&K, &Vocab);
            Command = P.Cmd.as_ref().map(|c| c.Name().to_string());
            let mut Ins = if P.Text.is_empty() { String::new() } else { text::Format(&P.Text, LastEndsWithSpace) };
            let IsBlock = matches!(P.Cmd, Some(text::Command::Block(_)));
            match &P.Cmd {
                Some(text::Command::Block(B)) => {
                    Logged = Some(format!("{} [bloc de texte]", Ins.trim()));
                    // inséré tel quel, séparé par une espace de ce qui précède
                    let Glued = if Ins.is_empty() { !LastEndsWithSpace } else { !Ins.ends_with(char::is_whitespace) };
                    if Glued && !B.starts_with(char::is_whitespace) { Ins.push(' '); }
                    Ins.push_str(B);
                }
                Some(text::Command::NewLine) => Ins.push('\n'),
                Some(text::Command::Paragraph) => Ins.push_str("\n\n"),
                _ => {}
            }
            Shown = Ins.trim().to_string();
            if !Ins.is_empty() && Allowed {
                Method = if IsBlock { insert::InsertBlock(Fg, &Ins, Cfg.NewLineShift) } else { insert::Insert(Fg, &Ins, Cfg.NewLineShift) };
                if Method != insert::Method::Admin {
                    LastInsert = Some((Hwnd, Ins.chars().count()));
                    LastEndsWithSpace = Ins.ends_with(char::is_whitespace);
                    LastHwnd = Hwnd;
                }
            }
            match P.Cmd {
                Some(text::Command::Undo) => {
                    if let Some((H, N)) = LastInsert.take() {
                        if H == Hwnd && Allowed {
                            insert::Backspace(N);
                            LastEndsWithSpace = true;
                        }
                    }
                }
                Some(text::Command::Enter) if Allowed && !insert::IsElevatedTarget(Fg) => {
                    insert::TypeText("\n", false);
                    // message parti ou ligne validée : plus rien à annuler
                    LastInsert = None;
                    LastEndsWithSpace = true;
                }
                Some(text::Command::Stop) => { let _ = StopTx.send(Ctl::Stop { Flush: false }); }
                _ => {}
            }
        }
        crate::journal::Write(&format!("   → {Method:?} dans « {Target} » ({}) : {:?}", insert::ClassName(Fg), Logged.as_ref().unwrap_or(&Shown)));
        Sink(Event::Final { Id: J.Id, Text: Shown, Method, Command, LatencyMs: Latency, InferMs: T.Ms as u64, Target });
        Back(&S);
    }
}

fn PartialThread(Cfg: Config, Sink: Sink, S: Arc<Shared>, P: engine::Engine) {
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let Interval = Duration::from_millis(Cfg.PartialIntervalMs);
    let (mut LastId, mut LastAt, mut Slow) = (u32::MAX, Instant::now(), 0);
    while !S.Shutdown.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
        if !S.PartialOn.load(SeqCst) || !S.Speaking.load(SeqCst) || S.FinalBusy.load(SeqCst) { continue; }
        let Id = S.UttId.load(SeqCst);
        if Id != LastId { LastId = Id; LastAt = Instant::now(); continue; }
        if LastAt.elapsed() < Interval { continue; }
        let Snap = S.Buffer.lock().unwrap().clone();
        if Snap.len() < 12_800 { continue; }
        LastAt = Instant::now();
        let Dur = Snap.len() as f64 / 16_000.0;
        if let Some(T) = P.Transcribe(&Snap, Cfg.PartialThreads, Some(&S.AbortPartial), false) {
            if S.UttId.load(SeqCst) != Id || !S.Speaking.load(SeqCst) { continue; }
            // partiel fait seulement de points : rien à montrer
            if !text::IsPunctOnly(&T.Text) { Sink(Event::Partial { Id, Text: text::CurrentVocabulary().Apply(&text::Dedup(&T.Text)) }); }
            // D19 : coupure si base dépasse 0,5 × temps réel trois fois de suite
            if T.Ms as f64 > 0.5 * Dur * 1000.0 { Slow += 1 } else { Slow = 0 }
            if Slow >= 3 { S.PartialOn.store(false, SeqCst); }
        }
    }
}
