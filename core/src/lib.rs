#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, improper_ctypes)]
// Kanto core, independent of the UI (testable without Tauri)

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
pub mod i18n;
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
