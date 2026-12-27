// Minimal wrapper around whisper.cpp: loading a model (Whisper or Parakeet), transcribing a segment,
// streaming Silero VAD
use crate::ffi::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

unsafe extern "C" fn LogCb(Level: ggml_log_level, Text: *const c_char, _U: *mut c_void) {
    // 3 = WARN, 4 = ERROR (INFO and DEBUG hidden: the streaming VAD logs on every call)
    let L = Level as i32;
    if (L == 3 || L == 4) && !Text.is_null() {
        let S = CStr::from_ptr(Text).to_string_lossy();
        // emitted when a partial text is deliberately aborted (abort_callback)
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
    /// context (weights) shareable between engines, each with its own compute state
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
    /// `Gpu`: GPU index (whisper.cpp order: dedicated and integrated GPUs), None = CPU
    pub fn Load(Path: &str, Name: &str, Gpu: Option<i32>) -> Result<Self, String> {
        EnsureBackends();
        let C = CString::new(Path).unwrap();
        let T0 = Instant::now();
        let Ctx = {
            let _G = GGML_LOCK.lock().unwrap();
            // the engine is inferred from the name: ggml-parakeet-*.bin is not a Whisper model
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
            return Err(crate::TrF!("chargement impossible : {}", "could not load: {}", Path));
        };
        eprintln!("model {Name} loaded in {} ms ({})", T0.elapsed().as_millis(), Gpu.map(|g| format!("GPU {g}")).unwrap_or("CPU".into()));
        Ok(Self { Ctx, Name: Name.into() })
    }

    /// Second engine on the same weights (partial text with Parakeet): avoids loading the model twice.
    /// None for Whisper.
    pub fn Fork(&self) -> Option<Engine> {
        let Model::Parakeet(Ctx, _) = &self.Ctx else { return None };
        let _G = GGML_LOCK.lock().unwrap();
        ParakeetState(Ctx.clone()).map(|Ctx| Engine { Ctx, Name: self.Name.clone() })
    }

    /// Transcribes a 16 kHz mono segment. `Abort` interrupts the computation (outdated partial text).
    pub fn Transcribe(&self, Samples: &[f32], Threads: i32, Abort: Option<&AtomicBool>, Fallback: bool) -> Option<Transcript> {
        self.TranscribeCtx(Samples, Threads, Abort, Fallback, false)
    }

    /// `FullCtx`: full audio context (1500 frames), for the 2nd attempt when the output is only punctuation
    pub fn TranscribeCtx(&self, Samples: &[f32], Threads: i32, Abort: Option<&AtomicBool>, Fallback: bool, FullCtx: bool) -> Option<Transcript> {
        // whisper.cpp ignores inputs < 1 s: pad with silence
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
        P.language = match crate::i18n::Current() { crate::i18n::Lang::Fr => c"fr", crate::i18n::Lang::En => c"en" }.as_ptr();
        P.no_context = true;
        P.single_segment = true;
        P.no_timestamps = true;
        P.print_progress = false;
        P.print_realtime = false;
        P.print_timestamps = false;
        P.print_special = false;
        P.suppress_blank = true;
        // audio context reduced to the segment duration (D17): 50 frames per second + margin
        // floor of 384 frames (7.7 s): below that, short segments (~1.5 s) go into a repetition loop
        P.audio_ctx = if FullCtx { 1500 } else { ((Buf.len() as f64 / 16_000.0 * 50.0) as i32 + 64).clamp(384, 1500) };
        // token cap (~10 per second of audio): without it, a repetition loop on a short segment
        // cost 8.6 s of inference (successive temperature fallbacks, phase 2 spike)
        P.max_tokens = (Samples.len() as f64 / 16_000.0 * 10.0) as i32 + 10;
        if !Fallback {
            // partial text: no temperature fallback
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
            // the shared context is freed with its last Arc
            Model::Parakeet(_, State) => unsafe { parakeet_free_state(*State) },
        }
    }
}

/// Parakeet: language detected by the model (no setting), no no-speech probability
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

/// Streaming Silero VAD: one speech probability per 512-sample window (32 ms)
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
            return Err(crate::TrF!("VAD introuvable : {}", "VAD not found: {}", Path));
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
    /// gpu_device value for whisper.cpp
    pub Index: i32,
    pub Name: String,
    pub Description: String,
    pub Integrated: bool,
}

/// Serializes the sensitive ggml calls (device enumeration, context initialization):
/// a model load concurrent with a Vulkan enumeration hung the app (mini-bench, D18 spike)
pub static GGML_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static GPUS: std::sync::OnceLock<Vec<GpuInfo>> = std::sync::OnceLock::new();
static BACKENDS: std::sync::Once = std::sync::Once::new();

/// Loads the ggml backends located next to the exe (ggml-cpu-<variant>.dll, ggml-vulkan.dll): the best
/// CPU variant for this processor, and Vulkan only if the driver is there (D24). Mandatory before any use.
pub fn EnsureBackends() {
    // folder of ggml.dll (not of the exe: cargo examples and tests run away from their DLLs)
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

/// GPUs seen by ggml, in the order whisper.cpp uses for gpu_device (enumerated once per process)
pub fn ListGpus() -> Vec<GpuInfo> {
    GPUS.get_or_init(|| { EnsureBackends(); let _G = GGML_LOCK.lock().unwrap(); EnumGpus() }).clone()
}

fn EnumGpus() -> Vec<GpuInfo> {
    let mut Out = Vec::new();
    unsafe {
        for I in 0..ggml_backend_dev_count() {
            let D = ggml_backend_dev_get(I);
            let T = ggml_backend_dev_type(D) as i32;
            // 1 = dedicated GPU, 2 = integrated GPU (enum ggml_backend_dev_type)
            if T == 1 || T == 2 {
                let Name = CStr::from_ptr(ggml_backend_dev_name(D)).to_string_lossy().into_owned();
                let Description = CStr::from_ptr(ggml_backend_dev_description(D)).to_string_lossy().into_owned();
                Out.push(GpuInfo { Index: Out.len() as i32, Name, Description, Integrated: T == 2 });
            }
        }
    }
    Out
}
