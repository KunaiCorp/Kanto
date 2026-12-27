// New version check (D38): latest release published on GitHub. Nothing is downloaded or installed.
use crate::net::{Get, ProxySettings};
use std::io::Read;
use std::time::Duration;

const LATEST_URL: &str = "https://api.github.com/repos/KunaiCorp/Kanto/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/KunaiCorp/Kanto/releases/tag/v";

/// "v1.2.3" or "1.2.3", nothing else: the version is used to build an address opened in the browser
fn ParseVersion(V: &str) -> Option<[u32; 3]> {
    let P: Vec<&str> = V.strip_prefix('v').unwrap_or(V).split('.').collect();
    if P.len() != 3 || P.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some([P[0].parse().ok()?, P[1].parse().ok()?, P[2].parse().ok()?])
}

pub fn IsNewer(Candidate: &str, Current: &str) -> bool {
    matches!((ParseVersion(Candidate), ParseVersion(Current)), (Some(A), Some(B)) if A > B)
}

fn FromJson(Json: &str) -> Result<String, String> {
    let V: serde_json::Value = serde_json::from_str(Json).map_err(|_| crate::Tr!("réponse illisible de GitHub", "unreadable response from GitHub"))?;
    let [A, B, C] = V["tag_name"].as_str().and_then(ParseVersion).ok_or(crate::Tr!("version illisible dans la réponse de GitHub", "unreadable version in the GitHub response"))?;
    Ok(format!("{A}.{B}.{C}"))
}

/// Number of the latest published version (drafts and prereleases excluded by GitHub)
pub fn Latest(Proxy: &ProxySettings) -> Result<String, String> {
    let R = Get(LATEST_URL, Proxy, Duration::from_secs(15))?;
    match R.Status {
        200 => {}
        403 | 429 => return Err(crate::Tr!("GitHub limite les demandes depuis ce réseau : réessayez plus tard", "GitHub is rate limiting this network: try again later").into()),
        S => return Err(crate::TrF!("réponse HTTP {} de GitHub", "HTTP response {} from GitHub", S)),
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
    /// Real network: cargo test -p kanto-core --release -- --ignored LatestOnline
    #[test]
    #[ignore]
    fn LatestOnline() {
        let V = Latest(&ProxySettings::default()).unwrap();
        println!("latest published version: {V}");
        assert!(ParseVersion(&V).is_some());
    }
}
