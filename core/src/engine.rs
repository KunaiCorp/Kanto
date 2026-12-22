// Enveloppe minimale de whisper.cpp : chargement d'un modèle (Whisper ou Parakeet), transcription d'un segment,
// VAD Silero en flux
use crate::ffi::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

unsafe extern "C" fn LogCb(Level: ggml_log_level, Text: *const c_char, _U: *mut c_void) {
    // 3 = WARN, 4 = ERROR (INFO et DEBUG masqués : la VAD en flux logue à chaque appel)
    let L = Level as i32;
    if (L == 3 || L == 4) && !Text.is_null() {
        let S = CStr::from_ptr(Text).to_string_lossy();
        // émis quand on interrompt volontairement un texte partiel (abort_callback)
        if S.contains("failed to encode") || S.contains("failed to decode") { return; }
        eprint!("[whisper] {}", CStr::from_ptr(Text).to_string_lossy());
    }
}

pub fn Quiet() {
    unsafe {
        whisper_log_set(Some(LogCb), std::ptr::null_mut());
        parakeet_log_set(Some(LogCb), std::ptr::null_mut());
    }
}

pub struct Transcript {
    pub Text: String,
    pub NoSpeech: f32,
    pub Ms: u128,
}

enum Model {
    Whisper(*mut whisper_context),
    /// contexte (poids) partageable entre moteurs, état de calcul propre à chacun
    Parakeet(Arc<ParakeetCtx>, *mut parakeet_state),
}

struct ParakeetCtx(*mut parakeet_context);
unsafe impl Send for ParakeetCtx {}
unsafe impl Sync for ParakeetCtx {}
impl Drop for ParakeetCtx {
    fn drop(&mut self) {
        unsafe { parakeet_free(self.0) };
    }
}

fn ParakeetState(Ctx: Arc<ParakeetCtx>) -> Option<Model> {
    let State = unsafe { parakeet_init_state(Ctx.0) };
    (!State.is_null()).then_some(Model::Parakeet(Ctx, State))
}

pub struct Engine {
    Ctx: Model,
    pub Name: String,
}
unsafe impl Send for Engine {}

unsafe extern "C" fn AbortCb(Data: *mut c_void) -> bool {
    (*(Data as *const AtomicBool)).load(Ordering::SeqCst)
}
unsafe extern "C" fn EncoderBeginCb(_C: *mut whisper_context, _S: *mut whisper_state, Data: *mut c_void) -> bool {
    !(*(Data as *const AtomicBool)).load(Ordering::SeqCst)
}

static NEVER: AtomicBool = AtomicBool::new(false);

impl Engine {
    /// `Gpu` : indice du GPU (ordre de whisper.cpp : GPU dédiés et intégrés), None = processeur
    pub fn Load(Path: &str, Name: &str, Gpu: Option<i32>) -> Result<Self, String> {
        EnsureBackends();
        let C = CString::new(Path).unwrap();
        let T0 = Instant::now();
        let Ctx = {
            let _G = GGML_LOCK.lock().unwrap();
            // le moteur se déduit du nom : ggml-parakeet-*.bin n'est pas un modèle Whisper
            if Name.starts_with("parakeet") {
                let mut P = unsafe { parakeet_context_default_params() };
                P.use_gpu = Gpu.is_some();
                P.gpu_device = Gpu.unwrap_or(0);
                let X = unsafe { parakeet_init_from_file_with_params_no_state(C.as_ptr(), P) };
                (!X.is_null()).then(|| Arc::new(ParakeetCtx(X))).and_then(ParakeetState)
            } else {
                let mut P = unsafe { whisper_context_default_params() };
                P.use_gpu = Gpu.is_some();
                P.gpu_device = Gpu.unwrap_or(0);
                let X = unsafe { whisper_init_from_file_with_params(C.as_ptr(), P) };
                (!X.is_null()).then_some(Model::Whisper(X))
            }
        };
        let Some(Ctx) = Ctx else {
            return Err(format!("chargement impossible : {Path}"));
        };
        eprintln!("modèle {Name} chargé en {} ms ({})", T0.elapsed().as_millis(), Gpu.map(|g| format!("GPU {g}")).unwrap_or("CPU".into()));
        Ok(Self { Ctx, Name: Name.into() })
    }

    /// Second moteur sur les mêmes poids (texte partiel avec Parakeet) : évite de charger le modèle deux fois.
    /// None pour Whisper.
    pub fn Fork(&self) -> Option<Engine> {
        let Model::Parakeet(Ctx, _) = &self.Ctx else { return None };
        let _G = GGML_LOCK.lock().unwrap();
        ParakeetState(Ctx.clone()).map(|Ctx| Engine { Ctx, Name: self.Name.clone() })
    }

    /// Transcrit un segment 16 kHz mono. `Abort` interrompt le calcul (texte partiel dépassé).
    pub fn Transcribe(&self, Samples: &[f32], Threads: i32, Abort: Option<&AtomicBool>, Fallback: bool) -> Option<Transcript> {
        self.TranscribeCtx(Samples, Threads, Abort, Fallback, false)
    }

    /// `FullCtx` : contexte audio complet (1500 trames), pour la 2e tentative quand la sortie n'est que ponctuation
    pub fn TranscribeCtx(&self, Samples: &[f32], Threads: i32, Abort: Option<&AtomicBool>, Fallback: bool, FullCtx: bool) -> Option<Transcript> {
        // whisper.cpp ignore les entrées < 1 s : complément de silence
        let mut Buf = Samples.to_vec();
        if Buf.len() < 17_600 {
            Buf.resize(17_600, 0.0);
        }
        let Flag: &AtomicBool = Abort.unwrap_or(&NEVER);
        let Ctx = match &self.Ctx {
            Model::Parakeet(X, State) => return Parakeet(X.0, *State, &Buf, Threads, Flag),
            Model::Whisper(X) => *X,
        };
        let mut P = unsafe { whisper_full_default_params(whisper_sampling_strategy_WHISPER_SAMPLING_GREEDY) };
        P.n_threads = Threads;
        P.language = b"fr\0".as_ptr() as *const c_char;
        P.no_context = true;
        P.single_segment = true;
        P.no_timestamps = true;
        P.print_progress = false;
        P.print_realtime = false;
        P.print_timestamps = false;
        P.print_special = false;
        P.suppress_blank = true;
        // contexte audio réduit à la durée du segment (D17) : 50 trames par seconde + marge
        // plancher de 384 trames (7,7 s) : en dessous, les segments courts (~1,5 s) partent en boucle de répétition
        P.audio_ctx = if FullCtx { 1500 } else { ((Buf.len() as f64 / 16_000.0 * 50.0) as i32 + 64).clamp(384, 1500) };
        // plafond de jetons (~10 par seconde d'audio) : sans lui, une boucle de répétition sur un segment court
        // a coûté 8,6 s d'inférence (replis en température successifs, spike phase 2)
        P.max_tokens = (Samples.len() as f64 / 16_000.0 * 10.0) as i32 + 10;
        if !Fallback {
            // texte partiel : pas de repli en température
            P.temperature_inc = 0.0;
        }
        P.abort_callback = Some(AbortCb);
        P.abort_callback_user_data = Flag as *const AtomicBool as *mut c_void;
        P.encoder_begin_callback = Some(EncoderBeginCb);
        P.encoder_begin_callback_user_data = Flag as *const AtomicBool as *mut c_void;

        let T0 = Instant::now();
        let Rc = unsafe { whisper_full(Ctx, P, Buf.as_ptr(), Buf.len() as i32) };
        if Rc != 0 || Flag.load(Ordering::SeqCst) {
            return None;
        }
        let N = unsafe { whisper_full_n_segments(Ctx) };
        let mut Text = String::new();
        let mut NoSpeech = 0f32;
        for I in 0..N {
            let T = unsafe { CStr::from_ptr(whisper_full_get_segment_text(Ctx, I)) };
            Text.push_str(&T.to_string_lossy());
            NoSpeech = NoSpeech.max(unsafe { whisper_full_get_segment_no_speech_prob(Ctx, I) });
        }
        Some(Transcript { Text: Text.trim().to_string(), NoSpeech, Ms: T0.elapsed().as_millis() })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        match &self.Ctx {
            Model::Whisper(X) => unsafe { whisper_free(*X) },
            // le contexte partagé est libéré avec son dernier Arc
            Model::Parakeet(_, State) => unsafe { parakeet_free_state(*State) },
        }
    }
}

/// Parakeet : langue détectée par le modèle (pas de réglage), pas de probabilité d'absence de parole
fn Parakeet(Ctx: *mut parakeet_context, State: *mut parakeet_state, Buf: &[f32], Threads: i32, Flag: &AtomicBool) -> Option<Transcript> {
    let mut P = unsafe { parakeet_full_default_params(parakeet_sampling_strategy_PARAKEET_SAMPLING_GREEDY) };
    P.n_threads = Threads;
    P.no_context = true;
    P.abort_callback = Some(AbortCb);
    P.abort_callback_user_data = Flag as *const AtomicBool as *mut c_void;
    let T0 = Instant::now();
    let Rc = unsafe { parakeet_full_with_state(Ctx, State, P, Buf.as_ptr(), Buf.len() as i32) };
    if Rc != 0 || Flag.load(Ordering::SeqCst) {
        return None;
    }
    let mut Text = String::new();
    for I in 0..unsafe { parakeet_full_n_segments_from_state(State) } {
        Text.push_str(&unsafe { CStr::from_ptr(parakeet_full_get_segment_text_from_state(State, I)) }.to_string_lossy());
    }
    Some(Transcript { Text: Text.trim().to_string(), NoSpeech: 0.0, Ms: T0.elapsed().as_millis() })
}

/// VAD Silero en flux : une probabilité de parole par fenêtre de 512 échantillons (32 ms)
pub struct Vad {
    Ctx: *mut whisper_vad_context,
}

impl Vad {
    pub fn Load(Path: &str) -> Result<Self, String> {
        EnsureBackends();
        let mut P = unsafe { whisper_vad_default_context_params() };
        P.n_threads = 1;
        P.use_gpu = false;
        let C = CString::new(Path).unwrap();
        let Ctx = unsafe { whisper_vad_init_from_file_with_params(C.as_ptr(), P) };
        if Ctx.is_null() {
            return Err(format!("VAD introuvable : {Path}"));
        }
        Ok(Self { Ctx })
    }

    pub fn Prob(&mut self, Chunk: &[f32]) -> f32 {
        unsafe {
            if !whisper_vad_detect_speech_no_reset(self.Ctx, Chunk.as_ptr(), Chunk.len() as i32) {
                return 0.0;
            }
            let N = whisper_vad_n_probs(self.Ctx);
            if N <= 0 { 0.0 } else { *whisper_vad_probs(self.Ctx).add(N as usize - 1) }
        }
    }

    pub fn Reset(&mut self) {
        unsafe { whisper_vad_reset_state(self.Ctx) };
    }
}

impl Drop for Vad {
    fn drop(&mut self) {
        unsafe { whisper_vad_free(self.Ctx) };
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    /// valeur de gpu_device pour whisper.cpp
    pub Index: i32,
    pub Name: String,
    pub Description: String,
    pub Integrated: bool,
}

/// Sérialise les appels ggml sensibles (énumération des périphériques, initialisation d'un contexte) :
/// un chargement de modèle concurrent d'une énumération Vulkan a bloqué l'app (mini-bench, spike D18)
pub static GGML_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static GPUS: std::sync::OnceLock<Vec<GpuInfo>> = std::sync::OnceLock::new();
static BACKENDS: std::sync::Once = std::sync::Once::new();

/// Charge les backends ggml placés à côté de l'exe (ggml-cpu-<variante>.dll, ggml-vulkan.dll) : la meilleure
/// variante CPU pour ce processeur, et Vulkan seulement si le pilote est là (D24). Obligatoire avant tout usage.
pub fn EnsureBackends() {
    // dossier de ggml.dll (et non celui de l'exe : les exemples et tests cargo tournent ailleurs que leurs DLL)
    BACKENDS.call_once(|| unsafe {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
        let Name: Vec<u16> = "ggml.dll\0".encode_utf16().collect();
        let mut Buf = [0u16; 1024];
        let N = GetModuleFileNameW(GetModuleHandleW(Name.as_ptr()), Buf.as_mut_ptr(), Buf.len() as u32) as usize;
        let Dll = std::path::PathBuf::from(String::from_utf16_lossy(&Buf[..N]));
        let Dir = Dll.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or(".".into());
        let C = std::ffi::CString::new(Dir).unwrap_or_default();
        ggml_backend_load_all_from_path(C.as_ptr());
    });
}

/// GPU vus par ggml, dans l'ordre utilisé par whisper.cpp pour gpu_device (énumérés une fois par processus)
pub fn ListGpus() -> Vec<GpuInfo> {
    GPUS.get_or_init(|| { EnsureBackends(); let _G = GGML_LOCK.lock().unwrap(); EnumGpus() }).clone()
}

fn EnumGpus() -> Vec<GpuInfo> {
    let mut Out = Vec::new();
    unsafe {
        for I in 0..ggml_backend_dev_count() {
            let D = ggml_backend_dev_get(I);
            let T = ggml_backend_dev_type(D) as i32;
            // 1 = GPU dédié, 2 = GPU intégré (enum ggml_backend_dev_type)
            if T == 1 || T == 2 {
                let Name = CStr::from_ptr(ggml_backend_dev_name(D)).to_string_lossy().into_owned();
                let Description = CStr::from_ptr(ggml_backend_dev_description(D)).to_string_lossy().into_owned();
                Out.push(GpuInfo { Index: Out.len() as i32, Name, Description, Integrated: T == 2 });
            }
        }
    }
    Out
}
