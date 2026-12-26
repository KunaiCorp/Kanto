#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, improper_ctypes)]
// Cœur de Kanto, indépendant de l'interface (testable sans Tauri)

mod ffi {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}
pub mod audio;
pub mod bench;
pub mod journal;
pub mod dictation;
pub mod engine;
pub mod hotkey;
mod hotkey_detector;
pub mod insert;
pub mod models;
pub mod net;
pub mod settings;
pub mod text;
pub mod update;

pub use dictation::{Config, Dictation, Event, Sink, State};
pub use engine::GpuInfo;
pub use settings::{Settings, Shortcut};
