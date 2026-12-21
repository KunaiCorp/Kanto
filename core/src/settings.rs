// Réglages persistants (§ 8) : %APPDATA%\Whisper_soft\config.json ; modèles dans %LOCALAPPDATA%\Whisper_soft\models
use crate::dictation::Config;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Shortcut {
    DoubleCtrl,
    CtrlAltSpace,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub Model: String,
    pub PartialText: bool,
    /// None = micro par défaut de Windows
    pub MicName: Option<String>,
    pub HangoverMs: u32,
    pub Shortcut: Shortcut,
    /// « à la ligne » envoie Maj+Entrée (messageries où Entrée envoie le message)
    pub NewLineShift: bool,
    /// None = dossier par défaut
    pub ModelsDir: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { Model: "small".into(), PartialText: true, MicName: None, HangoverMs: 700, Shortcut: Shortcut::DoubleCtrl, NewLineShift: false, ModelsDir: None }
    }
}

fn Env(K: &str) -> PathBuf {
    PathBuf::from(std::env::var(K).unwrap_or_else(|_| ".".into()))
}

pub fn ConfigPath() -> PathBuf {
    Env("APPDATA").join("Whisper_soft").join("config.json")
}

pub fn DefaultModelsDir() -> PathBuf {
    match std::env::var("WHISPER_SOFT_MODELS") {
        Ok(D) => PathBuf::from(D),
        Err(_) => Env("LOCALAPPDATA").join("Whisper_soft").join("models"),
    }
}

impl Settings {
    pub fn Load() -> Settings {
        std::fs::read_to_string(ConfigPath()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn Save(&self) -> Result<(), String> {
        let P = ConfigPath();
        std::fs::create_dir_all(P.parent().unwrap()).map_err(|e| e.to_string())?;
        let Json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // écriture atomique : fichier temporaire puis renommage
        let Tmp = P.with_extension("json.tmp");
        std::fs::write(&Tmp, Json).map_err(|e| e.to_string())?;
        std::fs::rename(&Tmp, &P).map_err(|e| e.to_string())
    }

    pub fn ModelsDir(&self) -> PathBuf {
        self.ModelsDir.as_ref().map(PathBuf::from).unwrap_or_else(DefaultModelsDir)
    }

    pub fn Validate(&mut self) {
        if crate::models::Find(&self.Model).map(|m| !m.Selectable).unwrap_or(true) { self.Model = "small".into(); }
        self.HangoverMs = self.HangoverMs.clamp(300, 2000);
    }

    /// Paramètres qui imposent de recharger le moteur quand ils changent
    pub fn EngineKey(&self) -> (String, bool, Option<String>, u32, bool, PathBuf) {
        (self.Model.clone(), self.PartialText, self.MicName.clone(), self.HangoverMs, self.NewLineShift, self.ModelsDir())
    }

    pub fn ToConfig(&self) -> Config {
        Config {
            ModelsDir: self.ModelsDir(),
            Model: self.Model.clone(),
            PartialModel: self.PartialText.then(|| crate::models::PARTIAL_KEY.to_string()),
            HangoverMs: self.HangoverMs as usize,
            MicName: self.MicName.clone(),
            NewLineShift: self.NewLineShift,
            ..Config::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn PartialJsonUsesDefaults() {
        let S: Settings = serde_json::from_str(r#"{"model":"base","hangoverMs":5000}"#).unwrap();
        assert_eq!(S.Model, "base");
        assert!(S.PartialText);
        let mut S = S;
        S.Validate();
        assert_eq!(S.HangoverMs, 2000);
    }
    #[test]
    fn UnknownModelFallsBack() {
        let mut S = Settings { Model: "silero-v5.1.2".into(), ..Default::default() };
        S.Validate();
        assert_eq!(S.Model, "small");
    }
    #[test]
    fn RoundTrip() {
        let S = Settings { MicName: Some("Micro (USB)".into()), Shortcut: Shortcut::CtrlAltSpace, ..Default::default() };
        let J = serde_json::to_string(&S).unwrap();
        assert!(J.contains("\"shortcut\":\"ctrlAltSpace\""), "{J}");
        assert_eq!(serde_json::from_str::<Settings>(&J).unwrap(), S);
    }
}
