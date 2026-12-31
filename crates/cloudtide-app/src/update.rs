//! Updates from GitHub Releases. The feed and the public key stand in
//! tauri.conf.json, which also makes and signs the installer.
use crate::{R, err};
use std::collections::HashMap;
use std::time::Duration;

/// This build's version; betas get theirs from scripts/build-beta.ps1 (see build.rs).
pub const VERSION: &str = env!("CLOUDTIDE_VERSION");

#[derive(serde::Deserialize)]
pub struct Release {
    pub version: String,
    platforms: HashMap<String, File>,
}

#[derive(serde::Deserialize)]
struct File {
    url: String,
    signature: String,
}

fn setting(path: &str) -> String {
    let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
    conf.pointer(path).and_then(|v| v.as_str()).expect("updater settings").to_string()
}

fn client() -> R<reqwest::Client> {
    reqwest::Client::builder().user_agent("CloudTide").connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).build().map_err(err)
}

async fn get(url: &str) -> R<reqwest::Response> {
    client()?.get(url).send().await.and_then(|r| r.error_for_status()).map_err(err)
}

fn newer(found: &str, than: &str) -> R<bool> {
    let v = |s: &str| semver::Version::parse(s.trim_start_matches('v')).map_err(err);
    Ok(v(found)? > v(than)?)
}

/// The newest release, when it is newer than this build.
pub async fn check() -> R<Option<Release>> {
    let r: Release = get(&setting("/plugins/updater/endpoints/0")).await?.json().await.map_err(err)?;
    Ok(newer(&r.version, VERSION)?.then_some(r))
}

/// Fails unless `data` was signed with CloudTide's key.
fn verify(data: &[u8], signature: &str, key: &str) -> R<()> {
    use base64::Engine;
    let text = |s: &str| -> R<String> { String::from_utf8(base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(err)?).map_err(err) };
    let key = minisign_verify::PublicKey::decode(&text(key)?).map_err(err)?;
    let signature = minisign_verify::Signature::decode(&text(signature)?).map_err(err)?;
    key.verify(data, &signature, true).map_err(err)
}

/// Downloads the newest release, checks its signature and starts its installer.
/// The caller quits then; the installer starts the new version.
pub async fn install(found: impl Fn(&str)) -> R<()> {
    let Some(r) = check().await? else { return Err("Güncelleme bulunamadı".into()) };
    found(&r.version);
    let file = r.platforms.get("windows-x86_64-nsis").or_else(|| r.platforms.get("windows-x86_64")).ok_or("Bu sürümde Windows paketi yok")?;
    let data = get(&file.url).await?.bytes().await.map_err(err)?;
    verify(&data, &file.signature, &setting("/plugins/updater/pubkey"))?;
    // A new folder each time: nothing else can have put a file there first.
    let dir = tempfile::Builder::new().prefix("CloudTide-update-").tempdir().map_err(err)?.keep();
    let setup = dir.join("CloudTide-setup.exe");
    std::fs::write(&setup, &data).map_err(err)?;
    // Progress window only, update in place, start the app again.
    std::process::Command::new(&setup).args(["/P", "/UPDATE", "/R"]).spawn().map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.2.0", "0.1.0").unwrap());
        assert!(newer("0.2.0", "0.2.0-beta.202612312130").unwrap());
        assert!(newer("v0.2.0-beta.202701010000", "0.2.0-beta.202612312130").unwrap());
        assert!(!newer("0.1.0", "0.2.0-beta.202612312130").unwrap());
        assert!(newer("latest", "0.1.0").is_err());
    }

    // A signature made with `cargo tauri signer sign` by a throwaway key.
    #[test]
    fn signatures() {
        const KEY: &str = include_str!("../tests/update.pub");
        const SIG: &str = include_str!("../tests/update.sig");
        assert!(verify(b"CloudTide test\n", SIG, KEY).is_ok());
        assert!(verify(b"CloudTide tesT\n", SIG, KEY).is_err());
        assert!(verify(b"CloudTide test\n", SIG, &setting("/plugins/updater/pubkey")).is_err());
    }
}
