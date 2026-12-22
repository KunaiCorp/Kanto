// Accès réseau des téléchargements (D27) : WinHTTP, la pile HTTP de Windows, pour se comporter comme Edge en entreprise.
// - proxy « système » : paramètres proxy Windows de l'utilisateur (adresse fixe, script PAC, détection WPAD) ;
// - proxy « manuel » : adresse saisie dans les réglages ; « aucun » : connexion directe ;
// - authentification au proxy : session Windows (Kerberos / NTLM) par défaut, sinon identifiant + mot de passe
//   (Basic, NTLM, Negotiate) ; le mot de passe est chiffré par DPAPI (lisible seulement par cette session Windows) ;
// - certificats vérifiés avec le magasin Windows : les proxys d'inspection TLS des entreprises sont acceptés.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, GlobalFree, LocalFree};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ProxyMode {
    #[default]
    System,
    None,
    Manual,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxySettings {
    pub Mode: ProxyMode,
    /// mode manuel : « http://hôte:port » ou « hôte:port »
    pub Url: String,
    /// vide = session Windows (Kerberos / NTLM)
    pub User: String,
    /// mot de passe chiffré DPAPI (hexadécimal), vide si aucun
    pub Password: String,
}

/// Adresse manuelle normalisée au format WinHTTP « hôte:port » (http par défaut, port 8080 si absent)
pub fn ParseManual(Url: &str) -> Result<String, String> {
    let U = Url.trim();
    let Rest = match U.split_once("://") {
        Some((S, R)) if S.eq_ignore_ascii_case("http") => R,
        Some((S, _)) => return Err(format!("protocole « {S} » non pris en charge : utilisez un proxy HTTP (http://hôte:port)")),
        None => U,
    };
    let Rest = Rest.trim_end_matches('/');
    if Rest.is_empty() || Rest.contains(['/', '@', ' ']) { return Err("adresse du proxy invalide (attendu : http://hôte:port)".into()); }
    let (Host, Port) = match Rest.rsplit_once(':') {
        Some((H, P)) => (H, P.parse::<u16>().map_err(|_| format!("port invalide : « {P} »"))?),
        None => (Rest, 8080),
    };
    if Host.is_empty() || Port == 0 { return Err("adresse du proxy invalide (attendu : http://hôte:port)".into()); }
    Ok(format!("{Host}:{Port}"))
}

// ---------- DPAPI ----------

fn Blob(B: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: B.len() as u32, pbData: B.as_ptr() as *mut u8 }
}

/// Chiffre pour l'utilisateur Windows courant (hexadécimal, vide si vide)
pub fn Protect(Plain: &str) -> Result<String, String> {
    if Plain.is_empty() { return Ok(String::new()); }
    unsafe {
        let mut Out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        if CryptProtectData(&Blob(Plain.as_bytes()), std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut Out) == 0 {
            return Err(format!("chiffrement du mot de passe impossible ({})", GetLastError()));
        }
        let Hex = std::slice::from_raw_parts(Out.pbData, Out.cbData as usize).iter().map(|b| format!("{b:02x}")).collect();
        LocalFree(Out.pbData as _);
        Ok(Hex)
    }
}

pub fn Unprotect(Hex: &str) -> Result<String, String> {
    if Hex.is_empty() { return Ok(String::new()); }
    let Bytes: Vec<u8> = (0..Hex.len()).step_by(2).filter_map(|i| Hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    unsafe {
        let mut Out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        if CryptUnprotectData(&Blob(&Bytes), std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut Out) == 0 {
            return Err("mot de passe du proxy illisible (enregistré par un autre utilisateur Windows ?) : saisissez-le à nouveau".into());
        }
        let S = String::from_utf8_lossy(std::slice::from_raw_parts(Out.pbData, Out.cbData as usize)).into_owned();
        LocalFree(Out.pbData as _);
        Ok(S)
    }
}

// ---------- WinHTTP ----------

fn W(S: &str) -> Vec<u16> {
    S.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn FromW(P: *const u16) -> Option<String> {
    if P.is_null() { return None; }
    let mut N = 0;
    while *P.add(N) != 0 { N += 1; }
    Some(String::from_utf16_lossy(std::slice::from_raw_parts(P, N)))
}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0); } } }
}

fn WinErr(What: &str) -> String {
    let Code = unsafe { GetLastError() };
    let Detail = match Code {
        12002 => "délai dépassé",
        12007 => "nom de serveur introuvable (DNS)",
        12029 => "connexion impossible (serveur ou proxy injoignable)",
        12030 => "connexion interrompue",
        12152 => "réponse invalide du serveur ou du proxy",
        12167 => "script de configuration du proxy (PAC) introuvable",
        12178 => "script de configuration du proxy (PAC) invalide",
        12180 => "détection automatique du proxy (WPAD) sans résultat",
        12175 | 12045 | 12044 => "certificat du serveur refusé par Windows",
        12017 => "annulé",
        _ => "",
    };
    if Detail.is_empty() { format!("{What} : erreur WinHTTP {Code}") } else { format!("{What} : {Detail} ({Code})") }
}

/// Réponse en cours de lecture (le corps se lit avec `Read`)
pub struct Response {
    // ordre de destruction : requête, connexion, session
    Request: Handle,
    _Connect: Handle,
    _Session: Handle,
    pub Status: u32,
    pub Length: Option<u64>,
}

impl Read for Response {
    fn read(&mut self, Buf: &mut [u8]) -> std::io::Result<usize> {
        let mut N = 0u32;
        if unsafe { WinHttpReadData(self.Request.0, Buf.as_mut_ptr() as _, Buf.len().min(u32::MAX as usize) as u32, &mut N) } == 0 {
            return Err(std::io::Error::other(WinErr("lecture")));
        }
        Ok(N as usize)
    }
}

fn SplitUrl(Url: &str) -> Result<(bool, String, u16, String), String> {
    let (Secure, Rest) = if let Some(R) = Url.strip_prefix("https://") { (true, R) } else if let Some(R) = Url.strip_prefix("http://") { (false, R) } else { return Err(format!("URL non prise en charge : {Url}")) };
    let (HostPort, Path) = Rest.find('/').map(|i| (&Rest[..i], &Rest[i..])).unwrap_or((Rest, "/"));
    let (Host, Port) = match HostPort.rsplit_once(':') {
        Some((H, P)) => (H, P.parse().map_err(|_| format!("port invalide dans {Url}"))?),
        None => (HostPort, if Secure { 443 } else { 80 }),
    };
    Ok((Secure, Host.to_string(), Port, Path.to_string()))
}

fn QueryNumber(Req: &Handle, Info: u32) -> Option<u64> {
    let mut V = 0u32;
    let mut Len = 4u32;
    let Done = unsafe { WinHttpQueryHeaders(Req.0, Info | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut V as *mut u32 as _, &mut Len, std::ptr::null_mut()) };
    (Done != 0).then_some(V as u64)
}

fn QueryString(Req: &Handle, Info: u32) -> Option<String> {
    let mut Buf = vec![0u16; 64];
    let mut Len = (Buf.len() * 2) as u32;
    let Done = unsafe { WinHttpQueryHeaders(Req.0, Info, std::ptr::null(), Buf.as_mut_ptr() as _, &mut Len, std::ptr::null_mut()) };
    (Done != 0).then(|| String::from_utf16_lossy(&Buf[..Len as usize / 2]))
}

/// GET en suivant les redirections, à travers le proxy choisi. `Timeout` : par étape (résolution, connexion, réception).
pub fn Get(Url: &str, Proxy: &ProxySettings, Timeout: Duration) -> Result<Response, String> {
    let (Secure, Host, Port, Path) = SplitUrl(Url)?;
    let Agent = W(concat!("Kanto/", env!("CARGO_PKG_VERSION")));
    let (Access, Named) = match Proxy.Mode {
        // paramètres de l'utilisateur (adresse, PAC, WPAD), Windows 8.1 et plus
        ProxyMode::System => (WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None),
        ProxyMode::None => (WINHTTP_ACCESS_TYPE_NO_PROXY, None),
        ProxyMode::Manual => (WINHTTP_ACCESS_TYPE_NAMED_PROXY, Some(W(&ParseManual(&Proxy.Url)?))),
    };
    let Bypass = W("<local>");
    let Password = Unprotect(&Proxy.Password)?;
    unsafe {
        let Session = Handle(WinHttpOpen(Agent.as_ptr(), Access,
            Named.as_ref().map(|n| n.as_ptr()).unwrap_or(std::ptr::null()),
            if Named.is_some() { Bypass.as_ptr() } else { std::ptr::null() }, 0));
        if Session.0.is_null() { return Err(WinErr("initialisation réseau")); }
        let Ms = Timeout.as_millis().min(i32::MAX as u128) as i32;
        WinHttpSetTimeouts(Session.0, Ms, Ms, Ms, Ms);
        // authentification intégrée (Kerberos / NTLM) acceptée pour le proxy et les serveurs
        let Policy = WINHTTP_AUTOLOGON_SECURITY_LEVEL_LOW;
        WinHttpSetOption(Session.0, WINHTTP_OPTION_AUTOLOGON_POLICY, &Policy as *const u32 as _, 4);
        let HostW = W(&Host);
        let Connect = Handle(WinHttpConnect(Session.0, HostW.as_ptr(), Port, 0));
        if Connect.0.is_null() { return Err(WinErr("connexion")); }
        let (Verb, PathW) = (W("GET"), W(&Path));
        let Request = Handle(WinHttpOpenRequest(Connect.0, Verb.as_ptr(), PathW.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), if Secure { WINHTTP_FLAG_SECURE } else { 0 }));
        if Request.0.is_null() { return Err(WinErr("requête")); }
        let (UserW, PassW) = (W(&Proxy.User), W(&Password));
        let mut Tried = 0;
        loop {
            if WinHttpSendRequest(Request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 { return Err(WinErr("envoi")); }
            if WinHttpReceiveResponse(Request.0, std::ptr::null_mut()) == 0 { return Err(WinErr("réponse")); }
            let Status = QueryNumber(&Request, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0) as u32;
            if Status != 407 && Status != 401 {
                let Length = QueryNumber(&Request, WINHTTP_QUERY_CONTENT_LENGTH);
                return Ok(Response { Request, _Connect: Connect, _Session: Session, Status, Length });
            }
            // 407 : le proxy demande une authentification
            let (mut Supported, mut First, mut Target) = (0u32, 0u32, 0u32);
            WinHttpQueryAuthSchemes(Request.0, &mut Supported, &mut First, &mut Target);
            let Scheme = [WINHTTP_AUTH_SCHEME_NEGOTIATE, WINHTTP_AUTH_SCHEME_NTLM, WINHTTP_AUTH_SCHEME_DIGEST, WINHTTP_AUTH_SCHEME_BASIC]
                .into_iter().find(|s| Supported & s != 0);
            let Integrated = matches!(Scheme, Some(WINHTTP_AUTH_SCHEME_NEGOTIATE | WINHTTP_AUTH_SCHEME_NTLM));
            let What = if Status == 407 { "proxy" } else { "serveur" };
            if Tried >= 2 || Scheme.is_none() || (Proxy.User.is_empty() && (!Integrated || Tried >= 1)) {
                let Names = QueryString(&Request, WINHTTP_QUERY_PROXY_AUTHENTICATE).unwrap_or_default();
                return Err(if Proxy.User.is_empty() {
                    format!("le {What} demande un identifiant et un mot de passe (HTTP {Status}{}) : renseignez-les dans les réglages réseau",
                        if Names.is_empty() { String::new() } else { format!(", {}", Names.split_whitespace().next().unwrap_or("")) })
                } else {
                    format!("identifiant ou mot de passe refusé par le {What} (HTTP {Status})")
                });
            }
            let (U, P) = if Proxy.User.is_empty() { (std::ptr::null(), std::ptr::null()) } else { (UserW.as_ptr(), PassW.as_ptr()) };
            let AuthTarget = if Status == 407 { WINHTTP_AUTH_TARGET_PROXY } else { WINHTTP_AUTH_TARGET_SERVER };
            if WinHttpSetCredentials(Request.0, AuthTarget, Scheme.unwrap(), U, P, std::ptr::null_mut()) == 0 { return Err(WinErr("authentification")); }
            Tried += 1;
        }
    }
}

/// Résumé des paramètres proxy de Windows pour l'utilisateur courant (affiché dans les réglages)
pub fn DescribeSystem() -> String {
    unsafe {
        let mut C: WINHTTP_CURRENT_USER_IE_PROXY_CONFIG = std::mem::zeroed();
        if WinHttpGetIEProxyConfigForCurrentUser(&mut C) == 0 { return "paramètres proxy de Windows illisibles".into(); }
        let (Pac, Fixed, Bypass) = (FromW(C.lpszAutoConfigUrl), FromW(C.lpszProxy), FromW(C.lpszProxyBypass));
        for P in [C.lpszAutoConfigUrl, C.lpszProxy, C.lpszProxyBypass] { if !P.is_null() { GlobalFree(P as _); } }
        let mut Parts = Vec::new();
        if let Some(P) = Pac { Parts.push(format!("script {P}")); }
        if let Some(F) = Fixed { Parts.push(format!("proxy {F}")); }
        if C.fAutoDetect != 0 { Parts.push("détection automatique".into()); }
        let _ = Bypass;
        if Parts.is_empty() { "Windows : aucun proxy configuré (connexion directe)".into() } else { format!("Windows : {}", Parts.join(", ")) }
    }
}

/// URL de test : petit fichier hébergé au même endroit que les modèles (mêmes redirections)
pub const TEST_URL: &str = "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin";

/// Vérifie qu'un téléchargement passe avec ces réglages ; renvoie un message lisible
pub fn Test(Proxy: &ProxySettings) -> Result<String, String> {
    let T0 = std::time::Instant::now();
    let mut R = Get(TEST_URL, Proxy, Duration::from_secs(15))?;
    if R.Status != 200 { return Err(format!("réponse HTTP {} du serveur des modèles", R.Status)); }
    let mut Buf = [0u8; 16384];
    let N = R.read(&mut Buf).map_err(|e| e.to_string())?;
    if N == 0 { return Err("réponse vide du serveur des modèles".into()); }
    let Route = match Proxy.Mode {
        ProxyMode::System => DescribeSystem(),
        ProxyMode::None => "connexion directe".into(),
        ProxyMode::Manual => format!("proxy {}", ParseManual(&Proxy.Url)?),
    };
    Ok(format!("Connexion réussie en {} ms ({Route}).", T0.elapsed().as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ManualAddress() {
        assert_eq!(ParseManual("http://proxy.corp.local:3128").unwrap(), "proxy.corp.local:3128");
        assert_eq!(ParseManual(" proxy:8080/ ").unwrap(), "proxy:8080");
        assert_eq!(ParseManual("10.0.0.1").unwrap(), "10.0.0.1:8080");
        assert!(ParseManual("socks5://proxy:1080").is_err());
        assert!(ParseManual("http://user:pw@proxy:8080").is_err());
        assert!(ParseManual("proxy:abc").is_err());
        assert!(ParseManual("").is_err());
    }
    #[test]
    fn PasswordRoundTrip() {
        let P = Protect("s3cret é").unwrap();
        assert!(!P.contains("s3cret") && P.len() > 100);
        assert_eq!(Unprotect(&P).unwrap(), "s3cret é");
        assert_eq!(Protect("").unwrap(), "");
        assert!(Unprotect("00ff").is_err());
    }
    #[test]
    fn Urls() {
        assert_eq!(SplitUrl("https://huggingface.co/a/b.bin").unwrap(), (true, "huggingface.co".into(), 443, "/a/b.bin".into()));
        assert_eq!(SplitUrl("http://127.0.0.1:9000").unwrap(), (false, "127.0.0.1".into(), 9000, "/".into()));
    }
}
