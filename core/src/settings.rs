// Réglages persistants (§ 8) : %APPDATA%\Kanto\config.json ; modèles dans %LOCALAPPDATA%\Kanto\models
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
    /// "auto" (mini-bench, D18), "cpu" ou "gpu:<n>"
    pub Acceleration: String,
    /// volume du son de début d'écoute, 0 (muet) à 100
    pub SoundVolume: u32,
    /// arrêt automatique de l'écoute après N secondes sans parole, 0 = jamais
    pub AutoStopSec: u32,
    /// lancement à l'ouverture de session (reflet de la clé Run du registre, gérée par l'app)
    pub LaunchAtLogin: bool,
    /// proxy des téléchargements (D27)
    pub Proxy: crate::net::ProxySettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self { Model: crate::models::DEFAULT_KEY.into(), PartialText: true, MicName: None, HangoverMs: 700, Shortcut: Shortcut::DoubleCtrl, NewLineShift: false, ModelsDir: None, Acceleration: "auto".into(), SoundVolume: 60, AutoStopSec: 0, LaunchAtLogin: false, Proxy: Default::default() }
    }
}

fn Env(K: &str) -> PathBuf {
    PathBuf::from(std::env::var(K).unwrap_or_else(|_| ".".into()))
}

/// Ancien nom (Whisper_soft, avant D26) : déplace %APPDATA%\Whisper_soft et %LOCALAPPDATA%\Whisper_soft vers
/// Kanto au premier lancement (réglages, mesure, position du HUD, modèles, journal). Sans effet ensuite.
pub fn MigrateLegacyDirs() {
    for Base in ["APPDATA", "LOCALAPPDATA"] {
        let (Old, New) = (Env(Base).join("Whisper_soft"), Env(Base).join("Kanto"));
        if Old.is_dir() && !New.exists() {
            match std::fs::rename(&Old, &New) {
                Ok(()) => eprintln!("données déplacées : {} → {}", Old.display(), New.display()),
                Err(E) => eprintln!("déplacement de {} impossible : {E}", Old.display()),
            }
        }
    }
}

pub fn ConfigPath() -> PathBuf {
    Env("APPDATA").join("Kanto").join("config.json")
}

pub fn DefaultModelsDir() -> PathBuf {
    match std::env::var("KANTO_MODELS") {
        Ok(D) => PathBuf::from(D),
        Err(_) => Env("LOCALAPPDATA").join("Kanto").join("models"),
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
        if crate::models::Find(&self.Model).map(|m| !m.Selectable).unwrap_or(true) { self.Model = crate::models::DEFAULT_KEY.into(); }
        self.HangoverMs = self.HangoverMs.clamp(300, 2000);
        self.SoundVolume = self.SoundVolume.min(100);
        self.AutoStopSec = self.AutoStopSec.min(600);
        if self.Acceleration != "auto" && self.Acceleration != "cpu" && crate::bench::ParseBackend(&self.Acceleration).is_none() {
            self.Acceleration = "auto".into();
        }
    }

    /// Paramètres qui imposent de recharger le moteur quand ils changent
    pub fn EngineKey(&self) -> (String, bool, Option<String>, u32, bool, PathBuf, String) {
        (self.Model.clone(), self.PartialText, self.MicName.clone(), self.HangoverMs, self.NewLineShift, self.ModelsDir(), self.Acceleration.clone())
    }

    /// Périphérique effectif : choix manuel, ou résultat du mini-bench s'il est à jour (sinon processeur)
    pub fn ResolveGpu(&self) -> Option<i32> {
        match self.Acceleration.as_str() {
            "cpu" => None,
            "auto" => {
                let Gpus = crate::engine::ListGpus();
                crate::bench::Load().filter(|b| crate::bench::IsCurrent(b, &self.Model, &Gpus)).and_then(|b| crate::bench::ParseBackend(&b.Chosen))
            }
            G => crate::bench::ParseBackend(G),
        }
    }

    /// Le mini-bench doit-il (re)tourner ? (mode auto, résultat absent ou périmé)
    pub fn NeedsBench(&self) -> bool {
        self.Acceleration == "auto" && !crate::bench::Load().map(|b| crate::bench::IsCurrent(&b, &self.Model, &crate::engine::ListGpus())).unwrap_or(false)
    }

    pub fn ToConfig(&self) -> Config {
        Config {
            ModelsDir: self.ModelsDir(),
            Model: self.Model.clone(),
            PartialModel: self.PartialText.then(|| crate::models::PartialKey(&self.Model).to_string()),
            HangoverMs: self.HangoverMs as usize,
            MicName: self.MicName.clone(),
            NewLineShift: self.NewLineShift,
            Gpu: self.ResolveGpu(),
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
        assert_eq!(S.Proxy.Mode, crate::net::ProxyMode::System);
        assert!(S.PartialText);
        let mut S = S;
        S.Validate();
        assert_eq!(S.HangoverMs, 2000);
    }
    #[test]
    fn UnknownModelFallsBack() {
        let mut S = Settings { Model: "silero-v5.1.2".into(), ..Default::default() };
        S.Validate();
        assert_eq!(S.Model, crate::models::DEFAULT_KEY);
    }
    #[test]
    fn RoundTrip() {
        let Proxy = crate::net::ProxySettings { Mode: crate::net::ProxyMode::Manual, Url: "proxy:3128".into(), ..Default::default() };
        let S = Settings { MicName: Some("Micro (USB)".into()), Shortcut: Shortcut::CtrlAltSpace, Proxy, ..Default::default() };
        let J = serde_json::to_string(&S).unwrap();
        assert!(J.contains("\"proxy\":{\"mode\":\"manual\",\"url\":\"proxy:3128\""), "{J}");
        assert!(J.contains("\"shortcut\":\"ctrlAltSpace\""), "{J}");
        assert_eq!(serde_json::from_str::<Settings>(&J).unwrap(), S);
    }
}
