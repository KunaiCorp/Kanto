// Lancement à l'ouverture de session : valeur « Kanto » de HKCU\...\CurrentVersion\Run (par utilisateur,
// sans administrateur). Le registre fait foi : la case des réglages reflète toujours son état réel.
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Kanto";

fn Wide(S: &str) -> Vec<u16> {
    S.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Commande attendue : chemin de l'exe en cours, entre guillemets
fn Command() -> Result<String, String> {
    let Exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\"", Exe.display()))
}

/// Valeur actuelle de la clé Run (None si absente)
fn Read() -> Option<String> { ReadNamed(VALUE_NAME) }

fn ReadNamed(ValueName: &str) -> Option<String> {
    let (Key, Name) = (Wide(RUN_KEY), Wide(ValueName));
    let mut Size: u32 = 0;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, Key.as_ptr(), Name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut Size) != ERROR_SUCCESS { return None; }
        let mut Buf = vec![0u16; (Size as usize).div_ceil(2)];
        if RegGetValueW(HKEY_CURRENT_USER, Key.as_ptr(), Name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), Buf.as_mut_ptr().cast(), &mut Size) != ERROR_SUCCESS { return None; }
        let Len = Buf.iter().position(|&c| c == 0).unwrap_or(Buf.len());
        Some(String::from_utf16_lossy(&Buf[..Len]))
    }
}

pub fn IsEnabled() -> bool {
    Read().is_some()
}

pub fn Set(Enabled: bool) -> Result<(), String> { SetNamed(VALUE_NAME, Enabled) }

fn SetNamed(ValueName: &str, Enabled: bool) -> Result<(), String> {
    let (Key, Name) = (Wide(RUN_KEY), Wide(ValueName));
    let Code = unsafe {
        if Enabled {
            let Value = Wide(&Command()?);
            RegSetKeyValueW(HKEY_CURRENT_USER, Key.as_ptr(), Name.as_ptr(), REG_SZ, Value.as_ptr().cast(), (Value.len() * 2) as u32)
        } else {
            let C = RegDeleteKeyValueW(HKEY_CURRENT_USER, Key.as_ptr(), Name.as_ptr());
            if C == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND { ERROR_SUCCESS } else { C }
        }
    };
    if Code == ERROR_SUCCESS { Ok(()) } else { Err(format!("Lancement à l'ouverture de session : erreur du registre {Code}")) }
}

/// Au démarrage : si l'exe a été déplacé (version portable), la valeur pointe vers l'ancien chemin
pub fn RefreshPath() {
    if let (Some(Current), Ok(Expected)) = (Read(), Command()) {
        if !Current.eq_ignore_ascii_case(&Expected) {
            if let Err(E) = Set(true) { eprintln!("{E}"); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // valeur de test distincte : ne touche pas à celle de l'utilisateur
    #[test]
    fn SetReadDelete() {
        let N = "KantoTest";
        SetNamed(N, true).unwrap();
        assert_eq!(ReadNamed(N), Some(Command().unwrap()));
        SetNamed(N, false).unwrap();
        assert_eq!(ReadNamed(N), None);
        SetNamed(N, false).unwrap(); // déjà absente : sans erreur
    }
}
