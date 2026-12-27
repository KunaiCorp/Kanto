// App language (D39): French or English, for the UI, messages, Whisper dictation and
// voice commands. "auto" follows the Windows display language; any language other than French = English.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    pub fn Code(self) -> &'static str {
        self.Pick("fr", "en")
    }

    pub fn Pick<'a>(self, Fr: &'a str, En: &'a str) -> &'a str {
        match self { Lang::Fr => Fr, Lang::En => En }
    }
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn Set(L: Lang) {
    ENGLISH.store(L == Lang::En, Relaxed);
}

pub fn Current() -> Lang {
    if ENGLISH.load(Relaxed) { Lang::En } else { Lang::Fr }
}

/// Windows LANGID: the low 10 bits give the primary language (0x0c = French, all regions)
fn FromLangId(Id: u16) -> Lang {
    if Id & 0x3ff == 0x0c { Lang::Fr } else { Lang::En }
}

pub fn System() -> Lang {
    FromLangId(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

/// Setting "auto" | "fr" | "en" → effective language
pub fn Resolve(Setting: &str) -> Lang {
    match Setting {
        "fr" => Lang::Fr,
        "en" => Lang::En,
        _ => System(),
    }
}

/// Fixed text in the current language
#[macro_export]
macro_rules! Tr {
    ($Fr:literal, $En:literal) => {
        match $crate::i18n::Current() { $crate::i18n::Lang::Fr => $Fr, $crate::i18n::Lang::En => $En }
    };
}

/// Same, with formatting (`format!`)
#[macro_export]
macro_rules! TrF {
    ($Fr:literal, $En:literal $(, $Arg:expr)*) => {
        match $crate::i18n::Current() { $crate::i18n::Lang::Fr => format!($Fr $(, $Arg)*), $crate::i18n::Lang::En => format!($En $(, $Arg)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn LangIds() {
        assert_eq!(FromLangId(0x040c), Lang::Fr); // fr-FR
        assert_eq!(FromLangId(0x0c0c), Lang::Fr); // fr-CA
        assert_eq!(FromLangId(0x0409), Lang::En); // en-US
        assert_eq!(FromLangId(0x0407), Lang::En); // de-DE
        assert_eq!(Resolve("fr"), Lang::Fr);
        assert_eq!(Resolve("en"), Lang::En);
    }
}
