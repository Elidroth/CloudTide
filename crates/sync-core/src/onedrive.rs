//! OneDrive via Microsoft Graph upload sessions: the server keeps the bytes
//! it has received, so a paused or stopped upload resumes where it stopped.
//! The session URL is saved to a file so resuming survives an app restart.

use crate::control::{RunState, SyncControl};
use crate::limit::{Meter, RateLimit};
use crate::transfer::ChunkTarget;
use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::Deserialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const GRAPH: &str = "https://graph.microsoft.com/v1.0";

/// Graph wants every chunk but the last to be a multiple of 320 KiB.
pub const CHUNK: usize = 16 * 320 * 1024; // 5 MiB

/// CloudTide's own Azure app registration. A public client ID, not a secret:
/// every desktop app that signs in to Microsoft ships one. Users just sign in.
const DEFAULT_CLIENT_ID: &str = "e6152c5d-e6ca-4b01-a812-eb67529059c4";

/// Optional override (Ayarlar → Microsoft uygulama kaydı); `CLOUDTIDE_CLIENT_ID` wins over both.
static CLIENT_ID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_client_id(id: &str) {
    *CLIENT_ID.lock().unwrap() = id.trim().to_string();
}
const SCOPE: &str = "Files.ReadWrite offline_access";

/// Personal OneDrive or OneDrive for work/school. Each has its own sign-in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Personal,
    Business,
}

impl Kind {
    fn authority(self) -> &'static str {
        match self {
            Kind::Personal => "https://login.microsoftonline.com/consumers/oauth2/v2.0",
            Kind::Business => "https://login.microsoftonline.com/organizations/oauth2/v2.0",
        }
    }

    fn vault(self) -> Result<keyring::Entry> {
        let user = match self {
            Kind::Personal => "onedrive-refresh-token",
            Kind::Business => "onedrive-business-refresh-token",
        };
        let entry = keyring::Entry::new("cloudtide", user)?;
        // shortcut: carries tokens over from the app's old name; drop once nobody runs a pre-rename build.
        if entry.get_password().is_err() {
            let old = keyring::Entry::new("drivesync", user)?;
            if let Ok(t) = old.get_password() {
                entry.set_password(&t)?;
                let _ = old.delete_credential();
            }
        }
        Ok(entry)
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

async fn token_request(http: &reqwest::Client, kind: Kind, form: &[(&str, &str)]) -> Result<Token> {
    Ok(http.post(format!("{}/token", kind.authority())).form(form).send().await?.json().await?)
}

/// Access tokens live an hour; reuse one for 50 minutes instead of
/// refreshing on every call.
static CACHE: std::sync::Mutex<Vec<(Kind, String, Instant)>> = std::sync::Mutex::new(Vec::new());

fn remember(kind: Kind, token: Option<&str>) {
    let mut c = CACHE.lock().unwrap();
    c.retain(|(k, ..)| *k != kind);
    if let Some(t) = token {
        c.push((kind, t.to_string(), Instant::now()));
    }
}

/// Returns an access token. Reuses the refresh token kept in Windows
/// Credential Manager; only when there is none (or it was revoked) does it
/// sign in through Microsoft's page in the browser: `open` gets its URL.
pub async fn sign_in(kind: Kind, open: impl FnOnce(&str)) -> Result<String> {
    if let Some(token) = saved_token(kind).await? {
        return Ok(token);
    }
    let t = browser_login(&reqwest::Client::new(), kind, &client_id()?, open).await?;
    if let Some(r) = &t.refresh_token {
        kind.vault()?.set_password(r)?;
    }
    remember(kind, t.access_token.as_deref());
    t.access_token.context("no access token")
}

/// An access token from the saved sign-in, without asking the user.
/// `None` when there is no saved sign-in or it expired / was revoked.
pub async fn saved_token(kind: Kind) -> Result<Option<String>> {
    if let Some((_, t, at)) = CACHE.lock().unwrap().iter().find(|(k, ..)| *k == kind)
        && at.elapsed() < Duration::from_secs(50 * 60)
    {
        return Ok(Some(t.clone()));
    }
    let vault = kind.vault()?;
    let Ok(saved) = vault.get_password() else { return Ok(None) };
    let id = client_id()?;
    let form = [("grant_type", "refresh_token"), ("client_id", &id), ("refresh_token", &saved), ("scope", SCOPE)];
    match token_request(&reqwest::Client::new(), kind, &form).await {
        Ok(Token { access_token: Some(access), refresh_token, .. }) => {
            if let Some(r) = refresh_token {
                vault.set_password(&r)?; // Microsoft rotates it on every use
            }
            remember(kind, Some(&access));
            Ok(Some(access))
        }
        _ => Ok(None),
    }
}

fn client_id() -> Result<String> {
    let own = CLIENT_ID.lock().unwrap().clone();
    Ok(std::env::var("CLOUDTIDE_CLIENT_ID").unwrap_or(if own.is_empty() { DEFAULT_CLIENT_ID.into() } else { own }))
}

/// Authorization code + PKCE: Microsoft's sign-in page sends the browser
/// back to a one-shot listener on this computer with the code. The
/// password only ever goes to Microsoft.
async fn browser_login(http: &reqwest::Client, kind: Kind, id: &str, open: impl FnOnce(&str)) -> Result<Token> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    // Registered as "http://localhost"; Microsoft accepts any port there.
    let redirect = format!("http://localhost:{}", listener.local_addr()?.port());
    let verifier = random_token()?;
    let challenge = b64url(&<sha2::Sha256 as sha2::Digest>::digest(verifier.as_bytes()));
    let state = random_token()?;
    let mut url = reqwest::Url::parse(&format!("{}/authorize", kind.authority()))?;
    url.query_pairs_mut()
        .append_pair("client_id", id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_mode", "query")
        .append_pair("scope", SCOPE)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("prompt", "select_account");
    open(url.as_str());

    let wait = async {
        loop {
            let (mut sock, _) = listener.accept().await?;
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await?;
            let req = String::from_utf8_lossy(&buf[..n]);
            let target = req.split_whitespace().nth(1).unwrap_or("/");
            let query = reqwest::Url::parse(&format!("http://localhost{target}"))?;
            let get = |k: &str| query.query_pairs().find(|(q, _)| q == k).map(|(_, v)| v.into_owned());
            if get("state").is_none() {
                // The browser also asks for /favicon.ico and the like.
                sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
                continue;
            }
            let ok = get("code").is_some() && get("state").as_deref() == Some(state.as_str());
            let text = if ok {
                "Oturum açıldı. Bu sekmeyi kapatıp CloudTide'e dönebilirsiniz."
            } else {
                "Oturum açılamadı. CloudTide'e dönüp yeniden deneyin."
            };
            let page = format!("<!doctype html><meta charset=utf-8><title>CloudTide</title><body style=\"font:16px Segoe UI;padding:40px\">{text}</body>");
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", page.len());
            sock.write_all(head.as_bytes()).await?;
            sock.write_all(page.as_bytes()).await?;
            if get("state").as_deref() != Some(state.as_str()) {
                bail!("sign-in answer did not match this request");
            }
            return match get("code") {
                Some(code) => anyhow::Ok(code),
                None => bail!("sign-in failed: {} {}", get("error").unwrap_or_default(), get("error_description").unwrap_or_default()),
            };
        }
    };
    let code = tokio::time::timeout(Duration::from_secs(10 * 60), wait).await.context("oturum açma 10 dakikada tamamlanmadı")??;
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", id),
        ("code", &code),
        ("redirect_uri", &redirect),
        ("code_verifier", &verifier),
        ("scope", SCOPE),
    ];
    let t = token_request(http, kind, &form).await?;
    if t.access_token.is_none() {
        bail!("sign-in failed: {} {}", t.error.unwrap_or_default(), t.error_description.unwrap_or_default());
    }
    Ok(t)
}

/// Opens `url` in the default browser. rundll32 takes it as one argument,
/// so the '&'s in a sign-in URL are not read as shell syntax.
pub fn open_in_browser(url: &str) -> Result<()> {
    std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()?;
    Ok(())
}

fn random_token() -> Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("random: {e}"))?;
    Ok(b64url(&b))
}

/// Base64url without padding, as PKCE wants it.
fn b64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn b64url_matches_rfc4648() {
        assert_eq!(super::b64url(b"f"), "Zg");
        assert_eq!(super::b64url(b"foob"), "Zm9vYg");
        assert_eq!(super::b64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(super::b64url(&[0xfb, 0xff]), "-_8");
        // RFC 7636 appendix B example
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(super::b64url(&<sha2::Sha256 as sha2::Digest>::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}

/// Forgets the saved sign-in; the next `sign_in` asks for a code again.
pub fn sign_out(kind: Kind) -> Result<()> {
    remember(kind, None);
    match kind.vault()?.delete_credential() {
        Err(keyring::Error::NoEntry) => Ok(()),
        r => Ok(r?),
    }
}

/// The folders directly inside `path` ("" = the drive's root), sorted, each
/// with whether it holds anything (worth an expand arrow).
pub async fn folders(graph: &str, token: &str, path: &str) -> Result<Vec<(String, bool)>> {
    #[derive(Deserialize)]
    struct Facet {
        #[serde(rename = "childCount", default)]
        child_count: u64,
    }
    #[derive(Deserialize)]
    struct Item {
        name: String,
        folder: Option<Facet>,
    }
    #[derive(Deserialize)]
    struct Page {
        value: Vec<Item>,
        #[serde(rename = "@odata.nextLink")]
        next: Option<String>,
    }
    let http = reqwest::Client::new();
    let mut url = Some(format!("{}?$select=name,folder&$top=200", path_url(graph, path, "children")));
    let mut out = Vec::new();
    while let Some(u) = url {
        let page: Page = http.get(&u).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        out.extend(page.value.into_iter().filter_map(|i| Some((i.name, i.folder?.child_count > 0))));
        url = page.next;
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    Ok(out)
}

/// (used, total) bytes of the drive.
pub async fn quota(graph: &str, token: &str) -> Result<(u64, u64)> {
    #[derive(Deserialize)]
    struct Quota {
        used: u64,
        total: u64,
    }
    #[derive(Deserialize)]
    struct Drive {
        quota: Quota,
    }
    let d: Drive = reqwest::Client::new()
        .get(format!("{graph}/me/drive?$select=quota"))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok((d.quota.used, d.quota.total))
}

/// `{graph}/me/drive/root:/{path}:/{action}`; an empty path is the root.
pub(crate) fn path_url(graph: &str, path: &str, action: &str) -> String {
    // '%' and '#' would otherwise be read as URL syntax, not file name.
    let path = path.trim_matches('/').replace('%', "%25").replace('#', "%23");
    if path.is_empty() { format!("{graph}/me/drive/root/{action}") } else { format!("{graph}/me/drive/root:/{path}:/{action}") }
}

pub(crate) fn rfc3339(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// One saved upload session per remote path, under %LOCALAPPDATA%.
pub fn session_file(remote: &str) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    // Hashed, not sanitized: "a/b" and "a_b" must never share a session.
    let mut h = std::hash::DefaultHasher::new();
    remote.trim_matches('/').hash(&mut h);
    let base = std::env::var("LOCALAPPDATA")?;
    Ok(PathBuf::from(base).join("cloudtide").join("sessions").join(format!("{:016x}.url", h.finish())))
}

pub struct OneDriveTarget {
    http: reqwest::Client,
    /// Graph root; tests point it at a fake server.
    pub graph: String,
    token: String,
    /// Path under the drive root, e.g. `Documents/report.pdf`.
    remote: String,
    total: u64,
    /// Holds the upload URL. That URL needs no token, so treat the file as
    /// a secret: anyone with it can write to this one upload until it expires.
    session_file: PathBuf,
    /// Checked while a chunk's body is being sent, so pause cuts the wire.
    ctl: SyncControl,
    /// Upload cap (shared with the settings page); unlimited by default.
    pub up: RateLimit,
    /// Counts sent bytes for the speed graph.
    pub meter: Meter,
    /// Local modified time (unix seconds) to give the OneDrive copy.
    pub mtime: Option<i64>,
}

impl OneDriveTarget {
    pub fn new(token: String, remote: &str, total: u64, session_file: PathBuf, ctl: SyncControl) -> Self {
        Self {
            http: reqwest::Client::new(),
            graph: GRAPH.into(),
            token,
            remote: remote.trim_matches('/').into(),
            total,
            session_file,
            ctl,
            up: RateLimit::new(0),
            meter: Meter::default(),
            mtime: None,
        }
    }

    async fn session_url(&self) -> Result<Option<String>> {
        match tokio::fs::read_to_string(&self.session_file).await {
            Ok(s) => Ok(Some(s.trim().to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn item_url(&self, action: &str) -> String {
        path_url(&self.graph, &self.remote, action)
    }

    async fn create_session(&self) -> Result<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Session {
            upload_url: String,
        }
        let mut item = serde_json::json!({ "@microsoft.graph.conflictBehavior": "replace" });
        if let Some(t) = self.mtime {
            item["fileSystemInfo"] = serde_json::json!({ "lastModifiedDateTime": rfc3339(t) });
        }
        let s: Session = self
            .http
            .post(self.item_url("createUploadSession"))
            .bearer_auth(&self.token)
            .json(&serde_json::json!({ "item": item }))
            .send()
            .await?
            .error_for_status()
            .context("createUploadSession")?
            .json()
            .await?;
        if let Some(dir) = self.session_file.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(&self.session_file, &s.upload_url).await?;
        Ok(s.upload_url)
    }
}

impl ChunkTarget for OneDriveTarget {
    async fn committed(&mut self) -> Result<u64> {
        let Some(url) = self.session_url().await? else { return Ok(0) };
        // The upload URL is pre-authorized: sending the token is an error.
        let mut resp = self.http.get(&url).send().await?;
        // 409 = Graph still finishing a cut-off chunk; it settles in seconds.
        for _ in 0..15 {
            if resp.status() != StatusCode::CONFLICT {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            resp = self.http.get(&url).send().await?;
        }
        if resp.status() == StatusCode::NOT_FOUND {
            // Expired or already finished: start over with a new session.
            self.reset().await?;
            return Ok(0);
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Status {
            next_expected_ranges: Vec<String>,
        }
        let st: Status = resp.error_for_status()?.json().await?;
        let first = st.next_expected_ranges.first().context("no expected range")?;
        Ok(first.split('-').next().unwrap_or("0").parse()?)
    }

    async fn reset(&mut self) -> Result<()> {
        if let Some(url) = self.session_url().await? {
            let _ = self.http.delete(&url).send().await; // best effort; it expires anyway
            tokio::fs::remove_file(&self.session_file).await?;
        }
        Ok(())
    }

    async fn put_chunk(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        let url = match self.session_url().await? {
            Some(u) => u,
            None => self.create_session().await?,
        };
        let end = offset + data.len() as u64 - 1;
        // Dropping this future does not stop the HTTP client: it keeps sending
        // the body in the background. So the body itself fails on pause/stop,
        // which kills the connection; Graph discards the incomplete chunk.
        let (ctl, up, meter) = (self.ctl.clone(), self.up.clone(), self.meter.clone());
        let pieces: Vec<Vec<u8>> = data.chunks(64 * 1024).map(<[u8]>::to_vec).collect();
        let body = futures_util::stream::iter(pieces).then(move |p| {
            let (ctl, up, meter) = (ctl.clone(), up.clone(), meter.clone());
            async move {
                up.take(p.len()).await;
                match ctl.state() {
                    RunState::Running => {
                        meter.add(p.len());
                        Ok(p)
                    }
                    _ => Err(std::io::Error::other("paused")),
                }
            }
        });
        let resp = self
            .http
            .put(&url)
            .header("Content-Range", format!("bytes {offset}-{end}/{}", self.total))
            .header("Content-Length", data.len()) // Graph rejects chunked uploads
            .body(reqwest::Body::wrap_stream(body))
            .send()
            .await?;
        if !resp.status().is_success() {
            bail!("chunk {offset}-{end}: {} {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        Ok(())
    }

    async fn finish(&mut self) -> Result<()> {
        if self.total == 0 {
            // Upload sessions cannot hold an empty file.
            self.http
                .put(self.item_url("content"))
                .bearer_auth(&self.token)
                .body(Vec::new())
                .send()
                .await?
                .error_for_status()?;
        }
        // The last chunk already completed the file; the session is gone.
        match tokio::fs::remove_file(&self.session_file).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
