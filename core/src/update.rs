// Recherche d'une nouvelle version (D38) : dernière release publiée sur GitHub. Rien n'est téléchargé ni installé.
use crate::net::{Get, ProxySettings};
use std::io::Read;
use std::time::Duration;

const LATEST_URL: &str = "https://api.github.com/repos/KunaiCorp/Kanto/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/KunaiCorp/Kanto/releases/tag/v";

/// « v1.2.3 » ou « 1.2.3 », rien d'autre : la version sert à construire une adresse ouverte dans le navigateur
fn ParseVersion(V: &str) -> Option<[u32; 3]> {
    let P: Vec<&str> = V.strip_prefix('v').unwrap_or(V).split('.').collect();
    if P.len() != 3 || P.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some([P[0].parse().ok()?, P[1].parse().ok()?, P[2].parse().ok()?])
}

pub fn IsNewer(Candidate: &str, Current: &str) -> bool {
    matches!((ParseVersion(Candidate), ParseVersion(Current)), (Some(A), Some(B)) if A > B)
}

fn FromJson(Json: &str) -> Result<String, String> {
    let V: serde_json::Value = serde_json::from_str(Json).map_err(|_| "réponse illisible de GitHub")?;
    let [A, B, C] = V["tag_name"].as_str().and_then(ParseVersion).ok_or("version illisible dans la réponse de GitHub")?;
    Ok(format!("{A}.{B}.{C}"))
}

/// Numéro de la dernière version publiée (brouillons et préversions exclus par GitHub)
pub fn Latest(Proxy: &ProxySettings) -> Result<String, String> {
    let R = Get(LATEST_URL, Proxy, Duration::from_secs(15))?;
    match R.Status {
        200 => {}
        403 | 429 => return Err("GitHub limite les demandes depuis ce réseau : réessayez plus tard".into()),
        S => return Err(format!("réponse HTTP {S} de GitHub")),
    }
    let mut Json = String::new();
    R.take(1 << 20).read_to_string(&mut Json).map_err(|e| e.to_string())?;
    FromJson(&Json)
}

pub fn PageUrl(Version: &str) -> String {
    format!("{RELEASE_PAGE}{Version}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn Versions() {
        assert!(IsNewer("1.1.0", "1.0.9") && IsNewer("v1.10.0", "1.9.0"));
        assert!(!IsNewer("1.0.0", "1.0.0") && !IsNewer("0.9.9", "1.0.0"));
        assert!(!IsNewer("2.0.0-beta", "1.0.0") && !IsNewer("+2.0.0", "1.0.0"));
        assert_eq!(FromJson(r#"{"tag_name":"v1.2.3"}"#).unwrap(), "1.2.3");
        assert!(FromJson(r#"{"tag_name":"v1.2.3&calc"}"#).is_err() && FromJson("<html>").is_err());
    }
    /// Réseau réel : cargo test -p kanto-core --release -- --ignored LatestOnline
    #[test]
    #[ignore]
    fn LatestOnline() {
        let V = Latest(&ProxySettings::default()).unwrap();
        println!("dernière version publiée : {V}");
        assert!(ParseVersion(&V).is_some());
    }
}
