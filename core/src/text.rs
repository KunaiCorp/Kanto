// Text post-processing: anti-hallucination filter, dictionary (D36), voice commands (D11, D37), formatting (D20)
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    NewLine,
    Paragraph,
    Undo,
    Stop,
    /// Enter key alone (sends a message), regardless of the Shift+Enter option
    Enter,
    /// custom text block (D37), inserted as is
    Block(String),
}

impl Command {
    /// Name sent to the HUD (without the block contents)
    pub fn Name(&self) -> &'static str {
        match self {
            Command::NewLine => "NewLine",
            Command::Paragraph => "Paragraph",
            Command::Undo => "Undo",
            Command::Stop => "Stop",
            Command::Enter => "Enter",
            Command::Block(_) => "Block",
        }
    }
}

pub struct Parsed {
    pub Text: String,
    pub Cmd: Option<Command>,
}

// D21 (proposed): long, distinctive commands, recognized with tolerance (see Parse)
// "efface ça" and "arrête l'écoute" are poorly recognized by Whisper ("et façon", "arrête les coups")
const COMMANDS_FR: &[(&str, Command)] = &[
    ("à la ligne", Command::NewLine),
    ("retour à la ligne", Command::NewLine),
    ("nouveau paragraphe", Command::Paragraph),
    ("efface la phrase", Command::Undo),
    ("annule la phrase", Command::Undo),
    ("supprime la phrase", Command::Undo),
    ("fin de dictée", Command::Stop),
    ("arrête la dictée", Command::Stop),
];

const COMMANDS_EN: &[(&str, Command)] = &[
    ("new line", Command::NewLine),
    ("new paragraph", Command::Paragraph),
    ("delete sentence", Command::Undo),
    ("delete the sentence", Command::Undo),
    ("scratch that", Command::Undo),
    ("end dictation", Command::Stop),
    ("stop dictation", Command::Stop),
];

// ---------- personal vocabulary (D36, D37) ----------

/// Rules compiled from the settings; read at every sentence, so editable without reloading the engine
#[derive(Default)]
pub struct Vocabulary {
    /// (folded words to recognize, replacement), longest first
    Rules: Vec<(Vec<String>, String)>,
    Commands: Vec<(String, Command)>,
}

static VOCABULARY: RwLock<Option<Arc<Vocabulary>>> = RwLock::new(None);

pub fn SetVocabulary(V: Vocabulary) {
    *VOCABULARY.write().unwrap() = Some(Arc::new(V));
}

pub fn CurrentVocabulary() -> Arc<Vocabulary> {
    VOCABULARY.read().unwrap().clone().unwrap_or_default()
}

/// Words of the text: (start, end, folded form). "+ # & @ _ %" are part of words (C++, C#, R&D).
fn Tokens(T: &str) -> Vec<(usize, usize, String)> {
    let mut Out: Vec<(usize, usize, String)> = Vec::new();
    let mut Open = false;
    for (I, C) in T.char_indices() {
        let Extra = "+#&@_%".contains(C);
        if !Extra && !C.is_alphanumeric() { Open = false; continue; }
        if !Open { Out.push((I, I, String::new())); Open = true; }
        let L = Out.last_mut().unwrap();
        L.1 = I + C.len_utf8();
        if Extra { L.2.push(C) } else { L.2.push_str(&Fold(C.encode_utf8(&mut [0; 4]))) }
    }
    Out
}

/// True if the text contains at least one recognizable word
pub fn HasWord(T: &str) -> bool {
    !Tokens(T).is_empty()
}

impl Vocabulary {
    /// `Dictionary`: (comma-separated variants, replacement); `Commands`: (phrase, command)
    pub fn New(Dictionary: &[(&str, &str)], Commands: Vec<(String, Command)>) -> Self {
        let mut Rules: Vec<(Vec<String>, String)> = Vec::new();
        for (From, To) in Dictionary {
            for V in From.split(',') {
                let Words: Vec<String> = Tokens(V).into_iter().map(|t| t.2).collect();
                if !Words.is_empty() { Rules.push((Words, To.trim().to_string())); }
            }
        }
        Rules.sort_by_key(|r| std::cmp::Reverse(r.0.len())); // stable sort: at equal length, the first one wins
        Self { Rules, Commands }
    }

    /// Replaces whole dictionary words, ignoring case and accents. Single pass:
    /// a replacement is never replaced in turn. Empty replacement = word removed ("euh").
    pub fn Apply(&self, T: &str) -> String {
        if self.Rules.is_empty() { return T.to_string(); }
        let W = Tokens(T);
        // between two words of an expression: spaces, hyphen, apostrophe, or attached dot ("3.5")
        let Joined = |I: usize| {
            let Gap = &T[W[I].1..W[I + 1].0];
            Gap == "." || Gap.chars().all(|c| c.is_whitespace() || "-'’".contains(c))
        };
        let (mut Out, mut Last, mut I) = (String::new(), 0usize, 0usize);
        while I < W.len() {
            let Hit = self.Rules.iter().find(|(P, _)| {
                I + P.len() <= W.len() && P.iter().enumerate().all(|(K, F)| W[I + K].2 == *F && (K == 0 || Joined(I + K - 1)))
            });
            let Some((P, To)) = Hit else { I += 1; continue };
            Out.push_str(&T[Last..W[I].0]);
            Last = W[I + P.len() - 1].1;
            I += P.len();
            if !To.is_empty() { Out.push_str(To); continue; }
            // word removed: rejoins punctuation and spaces, keeps the sentence-initial capital
            Out.truncate(Out.trim_end().len());
            let Rest = T[Last..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
            Last = T.len() - Rest.len();
            if Rest.is_empty() || Rest.starts_with(['.', '!', '?', '…']) { Out.truncate(Out.trim_end_matches([',', ' ']).len()); }
            if !Out.is_empty() && !Rest.is_empty() && !Rest.starts_with(['.', '…', ')']) { Out.push(' '); }
            if Out.is_empty() || Out.trim_end().ends_with(['.', '!', '?', '…']) {
                if let Some(C) = Rest.chars().next().filter(|c| c.is_lowercase()) {
                    // a dictionary word keeps its own case
                    let Known = I < W.len() && self.Rules.iter().any(|(P, _)| P[0] == W[I].2);
                    if !Known { Out.extend(C.to_uppercase()); Last += C.len_utf8(); }
                }
            }
        }
        Out.push_str(&T[Last..]);
        Out
    }
}

const HALLUCINATIONS: &[&str] = &[
    "sous-titres réalisés par", "sous-titrage", "sous titres réalisés", "amara.org", "merci d'avoir regardé",
    "abonnez-vous", "musique", "applaudissements", "rires",
    "thank you for watching", "thanks for watching", "subtitles by", "please subscribe",
];

// in English, these common words are only rejected on their own ("the music is too loud" stays text)
const HALLUCINATIONS_ALONE: &[&str] = &["music", "applause", "laughter"];

fn IsPunct(C: char) -> bool {
    ".,;:!?…«»\"“”()[]-–".contains(C)
}

/// Empty or without any letter or digit ("...", ". . .", "…")
pub fn IsPunctOnly(T: &str) -> bool {
    !T.chars().any(|c| c.is_alphanumeric())
}

pub fn Norm(T: &str) -> String {
    let L = T.to_lowercase().replace('’', "'");
    let S: String = L.chars().map(|c| if IsPunct(c) && c != '-' { ' ' } else { c }).collect();
    S.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Collapses an output that repeats the same word sequence ("annule la phrase annule la phrase ann…")
pub fn Dedup(T: &str) -> String {
    let W: Vec<&str> = T.split_whitespace().collect();
    let Key: Vec<String> = W.iter().map(|w| Fold(w)).collect();
    for P in 1..=W.len() / 2 {
        let Repeats = W.len() / P;
        if Repeats < 2 { break; }
        // all full repetitions identical, any remainder is a truncated start of the sequence
        let Same = (P..W.len()).all(|i| {
            let k = &Key[i];
            let r = &Key[i % P];
            k == r || (i == W.len() - 1 && r.starts_with(k.as_str()))
        });
        if Same {
            return W[..P].join(" ");
        }
    }
    T.to_string()
}

/// Strips [..] (..) *..* tags and rejects typical hallucination outputs
pub fn Clean(T: &str, NoSpeech: f32) -> Option<String> {
    let mut Out = String::new();
    let mut Depth = 0i32;
    let mut Star = false;
    for C in T.chars() {
        match C {
            '[' | '(' => Depth += 1,
            ']' | ')' => if Depth > 0 { Depth -= 1 },
            '*' => Star = !Star,
            _ if Depth == 0 && !Star => Out.push(C),
            _ => {}
        }
    }
    let Out = Dedup(&Out.split_whitespace().collect::<Vec<_>>().join(" "));
    let N = Norm(&Out);
    if N.is_empty() || N.chars().all(|c| !c.is_alphanumeric()) {
        return None;
    }
    if HALLUCINATIONS_ALONE.contains(&N.as_str()) || (HALLUCINATIONS.iter().any(|h| N.contains(h)) && N.split(' ').count() <= 8) {
        return None;
    }
    if NoSpeech > 0.6 && N.split(' ').count() <= 3 {
        return None;
    }
    Some(Out)
}

/// Folded form for comparison: lowercase, no accents, letters and digits only
pub fn Fold(T: &str) -> String {
    let mut O = String::new();
    for C in T.to_lowercase().chars() {
        let R = match C {
            'à' | 'â' | 'ä' | 'á' => "a", 'é' | 'è' | 'ê' | 'ë' => "e", 'î' | 'ï' | 'í' => "i", 'ô' | 'ö' | 'ó' => "o",
            'ù' | 'û' | 'ü' | 'ú' => "u", 'ç' => "c", 'œ' => "oe", 'æ' => "ae", 'ÿ' => "y",
            C if C.is_alphanumeric() => { O.push(C); continue; }
            _ => "",
        };
        O.push_str(R);
    }
    O
}

pub fn Lev(A: &str, B: &str) -> usize {
    let A: Vec<char> = A.chars().collect();
    let B: Vec<char> = B.chars().collect();
    let mut D: Vec<usize> = (0..=B.len()).collect();
    for I in 1..=A.len() {
        let mut Prev = D[0];
        D[0] = I;
        for J in 1..=B.len() {
            let Tmp = D[J];
            D[J] = (D[J] + 1).min(D[J - 1] + 1).min(Prev + if A[I - 1] == B[J - 1] { 0 } else { 1 });
            Prev = Tmp;
        }
    }
    D[B.len()]
}

/// A command is recognized if it is the whole segment or ends it (a command in the middle stays text).
/// Tolerance: edit distance on the folded form <= 15 % of the command's length (max 2).
/// Custom commands come before Kanto's on ties; single-word ones must be the whole
/// segment ("il manque la signature" stays text).
pub fn Parse(T: &str, Vocab: &Vocabulary) -> Parsed {
    ParseIn(T, Vocab, crate::i18n::Current())
}

/// Like `Parse`, with the built-in commands of a given language
pub fn ParseIn(T: &str, Vocab: &Vocabulary, Lang: crate::i18n::Lang) -> Parsed {
    let BuiltIn = match Lang { crate::i18n::Lang::Fr => COMMANDS_FR, crate::i18n::Lang::En => COMMANDS_EN };
    let Words: Vec<&str> = T.split_whitespace().collect();
    let mut Best: Option<(usize, usize, Command)> = None; // (distance, number of words in the command, command)
    let All = Vocab.Commands.iter().map(|(p, c)| (p.as_str(), c, true)).chain(BuiltIn.iter().map(|(p, c)| (*p, c, false)));
    for (Pat, Cmd, Custom) in All {
        let F = Fold(Pat);
        let PatWords = Pat.split_whitespace().count();
        let Len = F.chars().count();
        // user-chosen phrases: reduced tolerance, otherwise "la signature" triggers "ma signature"
        // and "envoyer le message" triggers "envoie le message"
        let Max = if Custom { usize::from(Len >= 14) } else { (Len * 15 / 100).min(2) };
        for K in 1..=Words.len().min(PatWords.max(4) + 2) {
            if PatWords == 1 && K != Words.len() { continue; }
            let Tail = Fold(&Words[Words.len() - K..].join(" "));
            if Tail.is_empty() { continue; }
            let D = Lev(&Tail, &F);
            // at equal distance, the longest command ("retour à la ligne" before "à la ligne")
            if D <= Max && Best.as_ref().map(|b| D < b.0 || (D == b.0 && K > b.1)).unwrap_or(true) {
                Best = Some((D, K, Cmd.clone()));
            }
        }
    }
    match Best {
        Some((_, K, Cmd)) => {
            let Before = Words[..Words.len() - K].join(" ");
            let Before = Before.trim_end_matches(|c: char| IsPunct(c) || c.is_whitespace()).to_string();
            // if the text before the command ends a sentence, keep its period
            let Before = if !Before.is_empty() && Words[Words.len() - K - 1].ends_with(['.', '!', '?']) { Words[..Words.len() - K].join(" ") } else { Before };
            Parsed { Text: Before, Cmd: Some(Cmd) }
        }
        None => Parsed { Text: T.trim().to_string(), Cmd: None },
    }
}

/// Initial capital + space if the previous insertion does not end with whitespace
pub fn Format(T: &str, PrevEndsWithSpace: bool) -> String {
    let mut C = T.chars();
    let Cap = match C.next() {
        Some(F) => F.to_uppercase().collect::<String>() + C.as_str(),
        None => String::new(),
    };
    if PrevEndsWithSpace || Cap.is_empty() { Cap } else { format!(" {Cap}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn Parse(T: &str) -> Parsed { super::Parse(T, &Vocabulary::default()) }
    #[test]
    fn EnglishCommands() {
        use crate::i18n::Lang;
        let En = |T: &str| super::ParseIn(T, &Vocabulary::default(), Lang::En);
        for (Said, Cmd) in [("New line.", Command::NewLine), ("new paragraph", Command::Paragraph), ("Scratch that.", Command::Undo),
                           ("Delete the sentence.", Command::Undo), ("End dictation", Command::Stop), ("Stop dictation.", Command::Stop)] {
            assert_eq!(En(Said).Cmd, Some(Cmd), "{Said}");
        }
        let P = En("I confirm the meeting, new line.");
        assert_eq!((P.Text.as_str(), P.Cmd), ("I confirm the meeting", Some(Command::NewLine)));
        assert_eq!(En("The new line of products is out.").Cmd, None);
        assert_eq!(En("We need to stop the server.").Cmd, None);
        // French commands are not active in English
        assert_eq!(En("Fin de dictée").Cmd, None);
        assert_eq!(Clean("Thanks for watching!", 0.1), None);
        assert_eq!(Clean("Music.", 0.1), None);
        assert!(Clean("The music is too loud.", 0.1).is_some());
    }
    #[test]
    fn DictionaryReplaces() {
        let V = Vocabulary::New(&[("kionix, kyo nix", "Kyonix"), ("c plus plus", "C++"), ("C#", "C sharp"), ("nix", "NIX"), ("post gré", "PostgreSQL")], vec![]);
        assert_eq!(V.Apply("Le serveur Kionix, puis KIONIX."), "Le serveur Kyonix, puis Kyonix.");
        assert_eq!(V.Apply("Installe Kyo-Nix ici"), "Installe Kyonix ici");
        assert_eq!(V.Apply("J'aime l'kionix en C plus plus."), "J'aime l'Kyonix en C++.");
        assert_eq!(V.Apply("C'est du c#"), "C'est du C sharp");
        assert_eq!(V.Apply("kionixien, unix"), "kionixien, unix"); // whole words only
        assert_eq!(V.Apply("Après le post, gré à gré"), "Après le post, gré à gré"); // punctuation separates
        assert_eq!(V.Apply("la base postgre et post gre"), "la base postgre et PostgreSQL");
    }
    #[test]
    fn DictionaryRemoves() {
        let V = Vocabulary::New(&[("euh", ""), ("npm", "npm")], vec![]);
        assert_eq!(V.Apply("Euh, je voulais, euh, tester."), "Je voulais, tester.");
        assert_eq!(V.Apply("C'est prêt. Euh élan, euh."), "C'est prêt. Élan.");
        assert_eq!(V.Apply("Tu viens euh ?"), "Tu viens ?");
        assert_eq!(V.Apply("Euh, npm marche"), "npm marche");
        assert!(IsPunctOnly(&V.Apply("Euh.")));
    }
    #[test]
    fn CustomCommands() {
        let Sign = Command::Block("Cordialement,\nJeremy".into());
        let V = Vocabulary::New(&[], vec![("ma signature".into(), Command::Stop), ("insère ma signature".into(), Sign.clone()), ("signature".into(), Command::Undo), ("envoie le message".into(), Command::Enter)]);
        let P = super::Parse("Insère ma signature.", &V);
        assert_eq!((P.Cmd, P.Text.as_str()), (Some(Sign.clone()), ""));
        let P = super::Parse("À demain. Insère ma signature.", &V);
        assert_eq!((P.Cmd, P.Text.as_str()), (Some(Sign), "À demain."));
        assert_eq!(super::Parse("Signature.", &V).Cmd, Some(Command::Undo));
        assert_eq!(super::Parse("Il manque la signature.", &V).Cmd, None);
        assert_eq!(super::Parse("On arrive, envoie le message.", &V).Cmd, Some(Command::Enter));
        assert_eq!(super::Parse("Envoi le message.", &V).Cmd, Some(Command::Enter));
        assert_eq!(super::Parse("Je vais envoyer le message.", &V).Cmd, None);
        assert_eq!(super::Parse("Fin de dictée", &V).Cmd, Some(Command::Stop));
        assert_eq!(Command::Block("secret".into()).Name(), "Block");
    }
    #[test]
    fn LongestCommandWins() {
        assert_eq!(Parse("Retour à la ligne.").Text, "");
    }
    #[test]
    fn CommandAlone() {
        let P = Parse("À la ligne.");
        assert_eq!(P.Cmd, Some(Command::NewLine));
        assert_eq!(P.Text, "");
    }
    #[test]
    fn CommandAtEnd() {
        let P = Parse("Je confirme la réunion, à la ligne.");
        assert_eq!(P.Cmd, Some(Command::NewLine));
        assert_eq!(P.Text, "Je confirme la réunion");
        let P = Parse("Je confirme la réunion. Nouveau paragraphe.");
        assert_eq!(P.Cmd, Some(Command::Paragraph));
        assert_eq!(P.Text, "Je confirme la réunion.");
    }
    #[test]
    fn CommandInMiddleIsText() {
        assert_eq!(Parse("Écrire à la ligne suivante le total.").Cmd, None);
        assert_eq!(Parse("Tu peux relire la phrase.").Cmd, None);
        assert_eq!(Parse("Il est à la plage.").Cmd, None);
    }
    #[test]
    fn RealWhisperOutputs() {
        // real outputs of base / small on the synthetic voice (phase 2 spike)
        for (T, C) in [("Et face la phrase.", Command::Undo), ("annule la phrase.", Command::Undo), ("Suprime la phrase.", Command::Undo),
                       ("A la ligne,", Command::NewLine), ("Retour à la ligne.", Command::NewLine), ("nouveau paragrafe", Command::Paragraph),
                       ("Nouveaux paragraphes", Command::Paragraph), ("fin de dicter", Command::Stop), ("Fin de dictée", Command::Stop)] {
            assert_eq!(Parse(T).Cmd, Some(C), "{T}");
        }
    }
    #[test]
    fn Hallucinations() {
        assert_eq!(Clean("[Musique]", 0.1), None);
        assert_eq!(Clean("Sous-titres réalisés par la communauté d'Amara.org", 0.2), None);
        assert_eq!(Clean("Merci d'avoir regardé !", 0.1), None);
        assert_eq!(Clean("Oui.", 0.9), None);
        assert_eq!(Clean("(rires) Bonjour à tous.", 0.1).as_deref(), Some("Bonjour à tous."));
        assert_eq!(Clean("La musique de demain sera jouée par l'orchestre du lycée Victor Hugo.", 0.1).is_some(), true);
    }
    #[test]
    fn Repetitions() {
        assert_eq!(Dedup("annule la phrase annule la phrase annule la phrase ann"), "annule la phrase");
        assert_eq!(Dedup("fin de dictée fin de dictée fin de dictée"), "fin de dictée");
        assert_eq!(Dedup("Il faudra redémarrer. Il faudra redémarrer. Il faudra red"), "Il faudra redémarrer.");
        assert_eq!(Dedup("oui oui"), "oui");
        assert_eq!(Dedup("Le serveur redémarre, le serveur redémarre vite."), "Le serveur redémarre, le serveur redémarre vite.");
    }
    #[test]
    fn Formatting() {
        assert_eq!(Format("pensez à vérifier.", false), " Pensez à vérifier.");
        assert_eq!(Format("élan", true), "Élan");
    }
}
