//! iCloud Drive through the services iCloud.com itself uses. Apple has no
//! public iCloud Drive API; this is the route rclone and DriveCraft take,
//! so Apple can change it without notice.
//!
//! Sign-in: Apple's SRP (the password never leaves this computer, only a
//! proof does), then a code from a trusted device. What stays afterwards
//! (cookies, trust token) is kept encrypted with Windows DPAPI under
//! %LOCALAPPDATA%\cloudtide; the password is never stored.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use num_bigint::BigUint;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::control::{RunState, SyncControl};
use crate::limit::{Meter, RateLimit};

const AUTH: &str = "https://idmsa.apple.com/appleauth/auth";
const SETUP: &str = "https://setup.icloud.com/setup/ws/1";
const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3.1 Safari/605.1.15";
/// iCloud.com's public web client id, sent by every iCloud web client.
const CLIENT_ID: &str = "d39ba9916b7251055b22c7f910e2ea796ee65e98b2ddecea8f5dde8d9d1a815d";
pub const ROOT: &str = "FOLDER::com.apple.CloudDocs::root";

// ---------- session state ----------

#[derive(Serialize, Deserialize, Default, Clone)]
struct Auth {
    apple_id: String,
    frame: String,
    cookies: Vec<(String, String)>,
    scnt: String,
    session_id: String,
    session_token: String,
    trust_token: String,
    country: String,
    attributes: String,
    drivews: String,
    docws: String,
    #[serde(default)]
    dsid: String,
}

impl Auth {
    /// Takes in the session headers and cookies of a response.
    fn absorb(&mut self, resp: &reqwest::Response) {
        let h = resp.headers();
        let take = |name: &str, into: &mut String| {
            if let Some(v) = h.get(name).and_then(|v| v.to_str().ok()).filter(|v| !v.is_empty()) {
                *into = v.to_string();
            }
        };
        take("x-apple-id-account-country", &mut self.country);
        take("x-apple-id-session-id", &mut self.session_id);
        take("x-apple-session-token", &mut self.session_token);
        take("x-apple-twosv-trust-token", &mut self.trust_token);
        take("scnt", &mut self.scnt);
        take("x-apple-auth-attributes", &mut self.attributes);
        for c in h.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()) {
            let Some((name, value)) = c.split(';').next().and_then(|p| p.split_once('=')) else { continue };
            let (name, value) = (name.trim().to_string(), value.trim().trim_matches('"').to_string());
            self.cookies.retain(|(n, _)| *n != name);
            if !value.is_empty() {
                self.cookies.push((name, value));
            }
        }
    }

    fn cookie_header(&self) -> String {
        self.cookies.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; ")
    }

    /// Headers of the idmsa.apple.com sign-in calls.
    fn signin(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let mut rb = rb
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("User-Agent", UA)
            .header("Origin", "https://idmsa.apple.com")
            .header("Referer", "https://idmsa.apple.com/")
            .header("X-Apple-Widget-Key", CLIENT_ID)
            .header("X-Apple-OAuth-Client-Id", CLIENT_ID)
            .header("X-Apple-OAuth-Client-Type", "firstPartyAuth")
            .header("X-Apple-OAuth-Redirect-URI", "https://www.icloud.com")
            .header("X-Apple-OAuth-Require-Grant-Code", "true")
            .header("X-Apple-OAuth-Response-Mode", "web_message")
            .header("X-Apple-OAuth-Response-Type", "code")
            .header("X-Apple-OAuth-State", &self.frame)
            .header("X-Apple-Frame-Id", &self.frame)
            .header("X-Requested-With", "XMLHttpRequest")
            .header("X-Apple-Mandate-Security-Upgrade", "0")
            .header("X-Apple-I-Require-UE", "true")
            .header("X-Apple-I-FD-Client-Info", format!(r#"{{"U":"{UA}","L":"en-US","Z":"GMT+03:00","V":"1.1","F":""}}"#));
        for (name, v) in [("X-Apple-Auth-Attributes", &self.attributes), ("scnt", &self.scnt), ("X-Apple-ID-Session-Id", &self.session_id)] {
            if !v.is_empty() {
                rb = rb.header(name, v);
            }
        }
        rb
    }

    /// Headers of the iCloud.com service calls.
    fn web(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        rb.header("Content-Type", "application/json")
            .header("Origin", "https://www.icloud.com")
            .header("Referer", "https://www.icloud.com/")
            .header("User-Agent", UA)
            .header("Cookie", self.cookie_header())
    }
}

fn session_path() -> Result<PathBuf> {
    let dir = PathBuf::from(std::env::var("LOCALAPPDATA").context("LOCALAPPDATA")?).join("cloudtide");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("icloud.session"))
}

fn save(a: &Auth) -> Result<()> {
    std::fs::write(session_path()?, dpapi::protect(&serde_json::to_vec(a)?)?)?;
    Ok(())
}

fn load() -> Result<Option<Auth>> {
    let p = session_path()?;
    if !p.exists() {
        return Ok(None);
    }
    Ok(serde_json::from_slice(&dpapi::unprotect(&std::fs::read(p)?)?).ok())
}

/// Forgets the iCloud sign-in on this computer.
pub fn sign_out() -> Result<()> {
    match std::fs::remove_file(session_path()?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The Apple ID this computer is signed in with.
pub fn signed_in() -> Option<String> {
    load().ok().flatten().filter(|a| !a.drivews.is_empty()).map(|a| a.apple_id)
}

mod dpapi {
    use anyhow::Result;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        unsafe {
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(out.pbData as _)));
            v
        }
    }

    /// Encrypts for the current Windows user only.
    pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptProtectData(&input, None, None, None, None, 0, &mut out)? };
        Ok(take(out))
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptUnprotectData(&input, None, None, None, None, 0, &mut out)? };
        Ok(take(out))
    }
}

// ---------- SRP (Apple's variant of SRP-6a, RFC 5054 2048-bit group) ----------

const N_HEX: &[u8] = b"AC6BDB41324A9A9BF166DE5E1389582FAF72B6651987EE07FC3192943DB56050A37329CBB4A099ED8193E0757767A13DD52312AB4B03310DCD7F48A9DA04FD50E8083969EDB767B0CF6095179A163AB3661A05FBD5FAAAE82918A9962F0B93B855F97993EC975EEAA80D740ADBF4FF747359D041D5C33EA71D281E446B14773BCA97B43A23FB801676BD207A436C6481F1D2B9078717461A5B9D32E688F87748544523B524B0D57D5EA77A2775D2ECFA032CFBDBF52FB3786160279004E57AE6AF874E7303CE53299CCC041C7BC308D82A5698F3A8D0C38271AE35F8E9DBFBB694B5C803D89F7AE435DE236D525F54759B65E372FCD68EF20FA7111F9E4AFF73";

fn group() -> (BigUint, BigUint) {
    (BigUint::parse_bytes(N_HEX, 16).expect("N"), BigUint::from(2u8))
}

/// Big-endian, left-padded to the 256 bytes of N.
fn pad(x: &BigUint) -> Vec<u8> {
    let b = x.to_bytes_be();
    let mut out = vec![0u8; 256usize.saturating_sub(b.len())];
    out.extend_from_slice(&b);
    out
}

fn h(parts: &[&[u8]]) -> Vec<u8> {
    let mut d = Sha256::new();
    for p in parts {
        d.update(p);
    }
    d.finalize().to_vec()
}

fn int(b: &[u8]) -> BigUint {
    BigUint::from_bytes_be(b)
}

/// The password as Apple's s2k / s2k_fo protocols turn it into the SRP secret.
fn derive_password(password: &str, salt: &[u8], iterations: u32, protocol: &str) -> Result<[u8; 32]> {
    let digest = Sha256::digest(password.as_bytes());
    let input: Vec<u8> = match protocol {
        "s2k" => digest.to_vec(),
        "s2k_fo" => digest.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes(),
        p => bail!("bilinmeyen Apple giriş protokolü: {p}"),
    };
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(&input, salt, iterations, &mut out);
    Ok(out)
}

/// x = H(salt | H(":" | key)): Apple leaves the user name out of x.
fn srp_x(salt: &[u8], key: &[u8]) -> BigUint {
    int(&h(&[salt, &h(&[b":", key])]))
}

fn srp_k(n: &BigUint, g: &BigUint) -> BigUint {
    int(&h(&[&n.to_bytes_be(), &pad(g)]))
}

/// The client's proofs (M1, M2) for the server's `b` and `salt`.
fn srp_proof(user: &str, a: &BigUint, salt: &[u8], key: &[u8], b_pub: &BigUint) -> Result<(Vec<u8>, Vec<u8>)> {
    let (n, g) = group();
    if *b_pub == BigUint::ZERO || *b_pub >= n {
        bail!("Apple'dan geçersiz SRP yanıtı");
    }
    let a_pub = g.modpow(a, &n);
    let u = int(&h(&[&pad(&a_pub), &pad(b_pub)]));
    if u == BigUint::ZERO {
        bail!("Apple'dan geçersiz SRP yanıtı");
    }
    let x = srp_x(salt, key);
    let kgx = (srp_k(&n, &g) * g.modpow(&x, &n)) % &n;
    let base = ((b_pub + &n) - kgx) % &n; // B - k*g^x, kept positive
    let s = base.modpow(&(a + u * x), &n);
    let k = h(&[&pad(&s)]);
    let hxor: Vec<u8> = h(&[&pad(&g)]).iter().zip(h(&[&n.to_bytes_be()])).map(|(x, y)| x ^ y).collect();
    let m1 = h(&[&hxor, &h(&[user.as_bytes()]), salt, &pad(&a_pub), &pad(b_pub), &k]);
    let m2 = h(&[&pad(&a_pub), &m1, &k]);
    Ok((m1, m2))
}

fn random(n: usize) -> Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("random: {e}"))?;
    Ok(b)
}

fn uuid4() -> Result<String> {
    let mut b = random(16)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hx: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("{}-{}-{}-{}-{}", &hx[..8], &hx[8..12], &hx[12..16], &hx[16..20], &hx[20..]))
}

// ---------- sign-in ----------

pub enum Step {
    Done,
    /// A code was sent to the user's trusted Apple devices; call [`verify`].
    NeedsCode,
}

/// A sign-in waiting for its two-factor code.
static PENDING: Mutex<Option<Auth>> = Mutex::new(None);

fn http() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().expect("http client")
}

/// Signs in with Apple ID and password. Apple usually asks for a code next.
pub async fn sign_in(apple_id: &str, password: &str) -> Result<Step> {
    let http = http();
    let mut a = Auth { apple_id: apple_id.trim().to_lowercase(), frame: format!("auth-{}", uuid4()?), ..Auth::default() };
    // A trust token from an earlier sign-in lets Apple skip the code.
    if let Some(old) = load().ok().flatten().filter(|o| o.apple_id == a.apple_id) {
        a.trust_token = old.trust_token;
    }
    let resp = http
        .get(format!("{AUTH}/authorize/signin"))
        .query(&[
            ("frame_id", a.frame.as_str()),
            ("language", "en_US"),
            ("skVersion", "7"),
            ("iframeId", &a.frame),
            ("client_id", CLIENT_ID),
            ("redirect_uri", "https://www.icloud.com"),
            ("response_type", "code"),
            ("response_mode", "web_message"),
            ("state", &a.frame),
            ("authVersion", "latest"),
        ])
        .header("Accept", "*/*")
        .header("User-Agent", UA)
        .send()
        .await?;
    a.absorb(&resp);
    let resp = a
        .signin(http.post(format!("{AUTH}/federate?isRememberMeEnabled=true")))
        .json(&json!({ "accountName": a.apple_id, "rememberMe": true }))
        .send()
        .await?;
    a.absorb(&resp);
    if !resp.status().is_success() {
        let st = resp.status();
        bail!("Apple hesabı tanınmadı ({st}): {}", resp.text().await.unwrap_or_default().chars().take(300).collect::<String>());
    }

    let secret = int(&random(32)?);
    let (n, g) = group();
    let a_pub = g.modpow(&secret, &n);
    // Apple sometimes refuses this step with -900007 and takes the same request
    // moments later (reported by icloudpd, pyicloud and fastlane).
    let mut tries = 0;
    let resp = loop {
        let resp = a
            .signin(http.post(format!("{AUTH}/signin/init")))
            .json(&json!({ "a": B64.encode(pad(&a_pub)), "accountName": a.apple_id, "protocols": ["s2k", "s2k_fo"] }))
            .send()
            .await?;
        a.absorb(&resp);
        if resp.status().is_success() {
            break resp;
        }
        let st = resp.status();
        let text = resp.text().await.unwrap_or_default();
        tries += 1;
        if text.contains("-900007") && tries < 4 {
            tokio::time::sleep(Duration::from_secs(3 * tries)).await;
            continue;
        }
        if text.contains("-900007") {
            bail!("Apple girişi şu an kabul etmiyor (-900007). Birkaç dakika sonra yeniden deneyin.");
        }
        bail!("Apple girişi başlatılamadı ({st}): {}", text.chars().take(300).collect::<String>());
    };
    #[derive(Deserialize)]
    struct Init {
        iteration: u32,
        salt: String,
        protocol: String,
        b: String,
        c: String,
    }
    let init: Init = resp.json().await?;
    let salt = B64.decode(&init.salt)?;
    let key = derive_password(password, &salt, init.iteration, &init.protocol)?;
    let (m1, m2) = srp_proof(&a.apple_id, &secret, &salt, &key, &int(&B64.decode(&init.b)?))?;
    let trust: Vec<&str> = [a.trust_token.as_str()].into_iter().filter(|t| !t.is_empty()).collect();
    let resp = a
        .signin(http.post(format!("{AUTH}/signin/complete?isRememberMeEnabled=true")))
        .json(&json!({
            "accountName": a.apple_id, "m1": B64.encode(m1), "m2": B64.encode(m2),
            "c": init.c, "rememberMe": true, "trustTokens": trust,
        }))
        .send()
        .await?;
    a.absorb(&resp);
    match resp.status().as_u16() {
        200 => {
            finish(&http, &mut a).await?;
            Ok(Step::Done)
        }
        409 => {
            // Newer iOS versions send the code only when asked.
            let resp = a.signin(http.put(format!("{AUTH}/verify/trusteddevice/securitycode"))).send().await?;
            a.absorb(&resp);
            *PENDING.lock().unwrap() = Some(a);
            Ok(Step::NeedsCode)
        }
        412 => {
            let resp = a.signin(http.post(format!("{AUTH}/repair/complete"))).json(&json!({})).send().await?;
            a.absorb(&resp);
            finish(&http, &mut a).await?;
            Ok(Step::Done)
        }
        401 | 403 => bail!("Apple ID veya parola yanlış"),
        s => bail!("Apple girişi başarısız ({s}): {}", resp.text().await.unwrap_or_default().chars().take(200).collect::<String>()),
    }
}

/// Completes the sign-in with the six-digit code from a trusted device.
pub async fn verify(code: &str) -> Result<()> {
    let http = http();
    let mut a = PENDING.lock().unwrap().clone().context("bekleyen bir iCloud girişi yok; baştan oturum açın")?;
    let resp = a
        .signin(http.post(format!("{AUTH}/verify/trusteddevice/securitycode")))
        .json(&json!({ "securityCode": { "code": code.trim() } }))
        .send()
        .await?;
    a.absorb(&resp);
    let accepted = resp.status().is_success() || (resp.status() == StatusCode::CONFLICT && resp.headers().contains_key("x-apple-session-token"));
    if !accepted {
        bail!("Kod kabul edilmedi ({}). Yeniden deneyin.", resp.status());
    }
    let resp = a.signin(http.get(format!("{AUTH}/2sv/trust"))).send().await?;
    a.absorb(&resp);
    finish(&http, &mut a).await?;
    *PENDING.lock().unwrap() = None;
    Ok(())
}

/// Opens the iCloud.com session and keeps it.
async fn finish(http: &reqwest::Client, a: &mut Auth) -> Result<()> {
    let resp = http
        .post(format!("{SETUP}/accountLogin"))
        .header("Content-Type", "application/json")
        .header("Origin", "https://www.icloud.com")
        .header("Referer", "https://www.icloud.com/")
        .header("User-Agent", UA)
        .json(&json!({
            "accountCountryCode": a.country, "dsWebAuthToken": a.session_token,
            "extended_login": true, "trustToken": a.trust_token,
        }))
        .send()
        .await?;
    a.absorb(&resp);
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_default();
    if status.as_u16() == 302 || body["domainToUse"].as_str().is_some() {
        // shortcut: China mainland accounts (iCloud.com.cn) are not supported; add their endpoints if needed.
        bail!("Bu Apple ID iCloud.com.cn kullanıyor; desteklenmiyor");
    }
    if !status.is_success() {
        bail!("iCloud oturumu açılamadı ({status})");
    }
    a.dsid = match &body["dsInfo"]["dsid"] {
        Value::String(d) => d.clone(),
        v => v.to_string(),
    };
    let ws = &body["webservices"];
    a.drivews = ws["drivews"]["url"].as_str().context("iCloud Drive bu hesapta kapalı")?.to_string();
    a.docws = ws["docws"]["url"].as_str().context("iCloud Drive bu hesapta kapalı")?.to_string();
    if ws["drivews"]["pcsRequired"].as_bool() == Some(true) {
        // Kept first, so trying again after the approval needs no new code.
        let mut pending = a.clone();
        pending.drivews.clear();
        save(&pending)?;
        pcs(http, a).await?;
    }
    save(a)
}

/// A setup.icloud.com call as iCloud.com makes it (JSON sent as text/plain).
async fn setup_call(http: &reqwest::Client, a: &mut Auth, name: &str, body: Option<&Value>) -> Result<Value> {
    let q = [("clientBuildNumber", "2522Project44"), ("clientMasteringNumber", "2522B2"), ("clientId", a.frame.trim_start_matches("auth-")), ("dsid", &a.dsid)];
    let url = format!("{SETUP}/{name}");
    let rb = match body {
        Some(b) => a.web(http.post(&url)).query(&q).header("Content-Type", "text/plain;charset=UTF-8").body(b.to_string()),
        None => a.web(http.get(&url)).query(&q),
    };
    let resp = rb.send().await?;
    a.absorb(&resp);
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!("iCloud {name} başarısız ({status}): {}", text.chars().take(300).collect::<String>());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// Advanced Data Protection: the user approves web access on a trusted
/// device, then iCloud hands out the keys for iCloud Drive (the order
/// icloud-photos-downloader uses).
async fn pcs(http: &reqwest::Client, a: &mut Auth) -> Result<()> {
    let flow = json!({ "workflowUuid": uuid4()?.to_uppercase() });
    let mut st = setup_call(http, a, "requestWebAccessState", Some(&flow)).await?;
    if st["isWebAccessAllowed"].as_bool() != Some(true) {
        bail!("Gelişmiş Veri Koruması açık ve web erişimi kapalı. iPhone'da Ayarlar › [adınız] › iCloud › \"iCloud Verilerine Web'den Eriş\" ayarını açıp yeniden oturum açın.");
    }
    if st["isICDRSDisabled"].as_bool() != Some(true) {
        // Advanced Data Protection is not really on: Apple keeps the keys and
        // refuses the consent request ("User has not disabled iCloud DRS").
        let body = json!({ "derivedFromUserAction": true, "appName": "iclouddrive", "isFinalAttempt": false, "workflowUuid": flow["workflowUuid"] });
        let _ = setup_call(http, a, "requestPCS", Some(&body)).await;
        return Ok(());
    }
    if st["isDeviceConsentedForPCS"].as_bool() != Some(true) {
        // This is what makes the iPhone ask "allow web access?".
        if let Err(e) = setup_call(http, a, "enableDeviceConsentForPCS", Some(&flow)).await {
            // pyicloud sends it as a bare POST; try that form before giving up.
            setup_call(http, a, "enableDeviceConsentForPCS", Some(&json!({}))).await.map_err(|e2| anyhow::anyhow!("{e:#} / {e2:#}"))?;
        }
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_secs(3)).await;
            st = setup_call(http, a, "requestWebAccessState", Some(&flow)).await?;
            if st["isDeviceConsentedForPCS"].as_bool() == Some(true) {
                break;
            }
        }
        if st["isDeviceConsentedForPCS"].as_bool() != Some(true) {
            bail!("iPhone'daki web erişimi onayı 5 dakika içinde verilmedi; yeniden oturum açın");
        }
    }
    let _ = setup_call(http, a, "generateSessionIdToken", None).await;
    let mut said = String::new();
    for i in 0..10 {
        let body = json!({ "derivedFromUserAction": i == 0, "appName": "iclouddrive", "isFinalAttempt": false, "workflowUuid": flow["workflowUuid"] });
        let v = setup_call(http, a, "requestPCS", Some(&body)).await?;
        if v["status"].as_str() == Some("success") {
            return Ok(());
        }
        said = v["message"].as_str().or(v["status"].as_str()).unwrap_or_default().to_string();
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    bail!("iCloud Drive anahtarları alınamadı; yeniden oturum açın (Apple: {said})")
}

// ---------- iCloud Drive ----------

/// One item of a listing.
pub struct Entry {
    pub path: String,
    pub id: String,
    pub dir: bool,
    pub size: u64,
    pub etag: String,
    pub mtime: i64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Item {
    drivewsid: String,
    #[serde(default)]
    name: String,
    extension: Option<String>,
    #[serde(rename = "type", default)]
    kind: String,
    size: Option<u64>,
    etag: Option<String>,
    date_modified: Option<String>,
    items: Option<Vec<Item>>,
    direct_children_count: Option<u64>,
    status: Option<String>,
}

impl Item {
    /// iCloud keeps names decomposed (NFD) and the extension apart.
    fn full_name(&self) -> String {
        let n = match self.extension.as_deref() {
            Some(e) if !e.is_empty() => format!("{}.{e}", self.name),
            _ => self.name.clone(),
        };
        n.nfc().collect()
    }

    fn dir(&self) -> bool {
        matches!(self.kind.as_str(), "FOLDER" | "APP_LIBRARY" | "APP_CONTAINER")
    }
}

/// A signed-in iCloud Drive.
pub struct Client {
    http: reqwest::Client,
    auth: tokio::sync::Mutex<Auth>,
    /// Lower-case path -> (drivewsid, etag), from the last listing.
    ids: Mutex<HashMap<String, (String, String)>>,
    /// For tests: the drivews / docws base URLs.
    fixed: bool,
}

impl Client {
    /// The saved session; fails if this computer is not signed in.
    pub fn open() -> Result<Self> {
        let a = load()?.filter(|a| !a.drivews.is_empty()).context("iCloud oturumu yok; yeniden oturum açın")?;
        Ok(Self { http: http(), auth: tokio::sync::Mutex::new(a), ids: Mutex::default(), fixed: false })
    }

    /// Against a fake server, for tests.
    pub fn fixed(base: &str) -> Self {
        let a = Auth { drivews: base.into(), docws: base.into(), ..Auth::default() };
        Self { http: http(), auth: tokio::sync::Mutex::new(a), ids: Mutex::default(), fixed: true }
    }

    /// Sends a service call; renews the session once when it expired and
    /// waits out iCloud's throttling and its occasional 400s / 5xx.
    async fn send(&self, build: impl Fn(&reqwest::Client, &Auth) -> reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let (mut tries, mut renewed) = (0, false);
        loop {
            let resp = {
                let a = self.auth.lock().await;
                a.web(build(&self.http, &a)).send().await?
            };
            self.auth.lock().await.absorb(&resp);
            let s = resp.status().as_u16();
            if matches!(s, 401 | 421) && !renewed && !self.fixed {
                renewed = true;
                self.renew().await?;
                continue;
            }
            if matches!(s, 400 | 408 | 409 | 429 | 500 | 502 | 503 | 504) && tries < 4 {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(1 << tries)).await;
                continue;
            }
            if s == 421 || s == 401 {
                bail!("iCloud oturumunun süresi doldu; yeniden oturum açın");
            }
            return Ok(resp);
        }
    }

    async fn renew(&self) -> Result<()> {
        let mut a = self.auth.lock().await.clone();
        finish(&self.http, &mut a).await.context("iCloud oturumunun süresi doldu; yeniden oturum açın")?;
        *self.auth.lock().await = a;
        Ok(())
    }

    async fn json(&self, path_on_drivews: &str, body: Value) -> Result<Value> {
        let url = format!("{}{path_on_drivews}", self.auth.lock().await.drivews);
        let resp = self.send(|h, _| h.post(&url).json(&body)).await?;
        if !resp.status().is_success() {
            bail!("iCloud isteği başarısız ({}): {path_on_drivews}", resp.status());
        }
        Ok(resp.json().await?)
    }

    /// The folders' details with their children.
    async fn folders_of(&self, ids: &[String]) -> Result<Vec<Item>> {
        let body: Vec<Value> = ids.iter().map(|id| json!({ "drivewsid": id, "partialData": false, "includeHierarchy": false })).collect();
        Ok(serde_json::from_value(self.json("/retrieveItemDetailsInFolders", Value::Array(body)).await?)?)
    }

    fn remember(&self, path: &str, it: &Item) {
        self.ids.lock().unwrap().insert(path.to_lowercase(), (it.drivewsid.clone(), it.etag.clone().unwrap_or_default()));
    }

    /// Everything under the folders `descend` accepts (by path).
    pub async fn walk(&self, descend: impl Fn(&str) -> bool) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut queue = vec![(String::new(), ROOT.to_string())];
        while !queue.is_empty() {
            let batch: Vec<(String, String)> = queue.drain(..queue.len().min(20)).collect();
            let ids: Vec<String> = batch.iter().map(|(_, id)| id.clone()).collect();
            for (folder, (prefix, _)) in self.folders_of(&ids).await?.into_iter().zip(&batch) {
                for it in folder.items.unwrap_or_default() {
                    let path = if prefix.is_empty() { it.full_name() } else { format!("{prefix}/{}", it.full_name()) };
                    self.remember(&path, &it);
                    let dir = it.dir();
                    if dir && descend(&path) {
                        queue.push((path.clone(), it.drivewsid.clone()));
                    }
                    let mtime = it
                        .date_modified
                        .as_deref()
                        .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                        .map_or(0, |d| d.timestamp());
                    out.push(Entry { path, id: it.drivewsid, dir, size: it.size.unwrap_or(0), etag: it.etag.unwrap_or_default(), mtime });
                }
            }
        }
        Ok(out)
    }

    /// The id of the folder at `path`, looking it up level by level if needed.
    async fn resolve(&self, path: &str) -> Result<String> {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Ok(ROOT.into());
        }
        if let Some((id, _)) = self.ids.lock().unwrap().get(&path.to_lowercase()) {
            return Ok(id.clone());
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let pid = Box::pin(self.resolve(parent)).await?;
        let folder = self.folders_of(&[pid]).await?.pop().context("klasör yok")?;
        for it in folder.items.unwrap_or_default() {
            let p = if parent.is_empty() { it.full_name() } else { format!("{parent}/{}", it.full_name()) };
            self.remember(&p, &it);
        }
        let id = self.ids.lock().unwrap().get(&path.to_lowercase()).map(|(id, _)| id.clone());
        id.with_context(|| format!("iCloud'da bulunamadı: {name}"))
    }

    /// Folders directly inside `path`, with whether each holds anything.
    /// The children of `path`: (name, has children, is a folder).
    pub async fn folders(&self, path: &str) -> Result<Vec<(String, bool, bool)>> {
        let id = self.resolve(path).await?;
        let folder = self.folders_of(&[id]).await?.pop().context("klasör yok")?;
        let mut out: Vec<(String, bool, bool)> = folder
            .items
            .unwrap_or_default()
            .into_iter()
            .map(|it| (it.full_name(), it.dir() && it.direct_children_count.is_none_or(|n| n > 0), it.dir()))
            .collect();
        out.sort_by_key(|(n, ..)| n.to_lowercase());
        Ok(out)
    }

    /// (used, total) bytes of the iCloud storage.
    pub async fn quota(&self) -> Result<(u64, u64)> {
        let resp = self.send(|h, _| h.post(format!("{SETUP}/storageUsageInfo")).json(&json!({}))).await?;
        let v: Value = resp.error_for_status()?.json().await?;
        let u = &v["storageUsageInfo"];
        Ok((u["usedStorageInBytes"].as_u64().unwrap_or(0), u["totalStorageInBytes"].as_u64().context("iCloud kotası okunamadı")?))
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let pid = self.resolve(parent).await?;
        let v = self
            .json(
                "/createFolders",
                json!({ "destinationDrivewsId": pid, "folders": [{ "clientId": format!("FOLDER::UNKNOWN_ZONE::TempId-{}", uuid4()?), "name": name }] }),
            )
            .await?;
        let it: Item = serde_json::from_value(v["folders"][0].clone()).context("iCloud klasör yanıtı okunamadı")?;
        if it.status.as_deref().is_some_and(|s| s != "OK") {
            bail!("{path}: iCloud'da klasör oluşturulamadı ({})", it.status.unwrap_or_default());
        }
        self.remember(path, &it);
        Ok(())
    }

    /// Moves an item to iCloud's "Recently Deleted".
    pub async fn trash(&self, id: &str, etag: &str) -> Result<()> {
        let mut etag = etag.to_string();
        for _ in 0..2 {
            let v = self.json("/moveItemsToTrash", json!({ "items": [{ "drivewsid": id, "etag": etag, "clientId": id }] })).await?;
            let it: Item = serde_json::from_value(v["items"][0].clone()).unwrap_or_default();
            match it.status.as_deref() {
                Some("OK") | None => return Ok(()),
                Some("ETAG_CONFLICT") => etag = it.etag.unwrap_or_default(),
                Some(s) => bail!("iCloud'dan silinemedi ({s})"),
            }
        }
        bail!("iCloud'dan silinemedi (sürüm çakışması)")
    }

    /// The bytes `from..` (or `from..to`) of a file.
    pub async fn content(&self, id: &str, from: u64, to: Option<u64>) -> Result<reqwest::Response> {
        let mut parts = id.splitn(3, "::");
        let (_, zone, doc) = (parts.next(), parts.next().context("id")?, parts.next().context("id")?);
        let url = format!("{}/ws/{zone}/download/by_id", self.auth.lock().await.docws);
        let resp = self.send(|h, _| h.get(&url).query(&[("document_id", doc)])).await?;
        if !resp.status().is_success() {
            bail!("iCloud indirme adresi alınamadı ({})", resp.status());
        }
        let v: Value = resp.json().await?;
        let mut link = v["data_token"]["url"].as_str().or(v["package_token"]["url"].as_str()).context("iCloud indirme adresi yok (paket olabilir)")?.to_string();
        let range = match to {
            Some(t) => format!("bytes={from}-{}", t.saturating_sub(1)),
            None => format!("bytes={from}-"),
        };
        for _ in 0..3 {
            let resp = self.send(|h, _| h.get(&link).header("Range", &range)).await?;
            match resp.status().as_u16() {
                // iCloud's own "go elsewhere"
                330 | 301 | 302 | 307 => link = resp.headers().get("location").and_then(|l| l.to_str().ok()).context("yönlendirme")?.to_string(),
                _ => return Ok(resp),
            }
        }
        bail!("iCloud indirme yönlendirmesi bitmedi")
    }

    /// Uploads `src` to `path`, replacing the file there. `false` = paused or
    /// stopped: iCloud cannot resume, so the next try starts over.
    pub async fn upload(&self, src: &Path, path: &str, size: u64, mtime: i64, ctl: &SyncControl, up: &RateLimit, meter: &Meter) -> Result<bool> {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let pid = self.resolve(parent).await?;
        let zone = pid.split("::").nth(1).unwrap_or("com.apple.CloudDocs").to_string();
        let parent_doc = pid.rsplit("::").next().unwrap_or("root").to_string();
        let docws = self.auth.lock().await.docws.clone();
        let mime = "application/octet-stream";

        let resp = self
            .send(|h, _| h.post(format!("{docws}/ws/{zone}/upload/web")).json(&json!({ "filename": name, "type": "FILE", "size": size.to_string(), "content_type": mime })))
            .await?;
        if !resp.status().is_success() {
            bail!("iCloud gönderme başlatılamadı ({})", resp.status());
        }
        let v: Value = resp.json().await?;
        let (url, doc_id) = (v[0]["url"].as_str().context("gönderme adresi yok")?.to_string(), v[0]["document_id"].as_str().context("belge kimliği yok")?.to_string());

        // The body fails on pause/stop, which cuts the connection at once.
        let file = tokio::fs::File::open(src).await?;
        let (ctl2, up2, meter2) = (ctl.clone(), up.clone(), meter.clone());
        let body = futures_util::stream::unfold(file, move |mut f| {
            let (ctl, up, meter) = (ctl2.clone(), up2.clone(), meter2.clone());
            async move {
                use tokio::io::AsyncReadExt;
                let mut buf = vec![0u8; 64 * 1024];
                let n = match f.read(&mut buf).await {
                    Ok(0) => return None,
                    Ok(n) => n,
                    Err(e) => return Some((Err(e), f)),
                };
                buf.truncate(n);
                up.take(n).await;
                if ctl.state() != RunState::Running {
                    return Some((Err(std::io::Error::other("paused")), f));
                }
                meter.add(n);
                Some((Ok(buf), f))
            }
        });
        let sent = self
            .http
            .post(&url)
            .header("Content-Type", mime)
            .header("Content-Length", size)
            .header("Cookie", self.auth.lock().await.cookie_header())
            .header("Origin", "https://www.icloud.com")
            .header("User-Agent", UA)
            .body(reqwest::Body::wrap_stream(body))
            .send()
            .await;
        if ctl.state() != RunState::Running {
            return Ok(false);
        }
        let resp = sent?;
        if !resp.status().is_success() {
            bail!("iCloud'a gönderilemedi ({})", resp.status());
        }
        let single = resp.json::<Value>().await?["singleFile"].clone();

        // The old file goes to "Recently Deleted" only now that the new bytes are up.
        let old = self.ids.lock().unwrap().get(&path.to_lowercase()).cloned();
        if let Some((id, etag)) = old.filter(|(id, _)| id.starts_with("FILE::")) {
            self.trash(&id, &etag).await?;
        }
        let ms = mtime * 1000;
        let commit = json!({
            "allow_conflict": true, "btime": ms, "mtime": ms, "command": "add_file", "create_short_guid": true,
            "data": {
                "receipt": single["receipt"], "reference_signature": single["referenceChecksum"],
                "signature": single["fileChecksum"], "size": single["size"], "wrapping_key": single["wrappingKey"],
            },
            "document_id": doc_id,
            "file_flags": { "is_executable": false, "is_hidden": false, "is_writable": true },
            "path": { "path": name, "starting_document_id": parent_doc },
        });
        let resp = self.send(|h, _| h.post(format!("{docws}/ws/{zone}/update/documents")).json(&commit)).await?;
        if !resp.status().is_success() {
            bail!("iCloud'a kaydedilemedi ({})", resp.status());
        }
        self.ids.lock().unwrap().remove(&path.to_lowercase());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_is_the_rfc5054_2048_bit_prime() {
        let (n, _) = group();
        assert_eq!(n.bits(), 2048);
        assert_eq!(N_HEX.len(), 512);
    }

    #[test]
    fn srp_client_and_server_agree() {
        // Play Apple's side with the same formulas: the session keys must match.
        let (n, g) = group();
        let salt = b"0123456789abcdef";
        let key = derive_password("parola", salt, 1000, "s2k").unwrap();
        let x = srp_x(salt, &key);
        let v = g.modpow(&x, &n); // what Apple stores
        let (a, b) = (int(&random(32).unwrap()), int(&random(32).unwrap()));
        let a_pub = g.modpow(&a, &n);
        let b_pub = (srp_k(&n, &g) * &v + g.modpow(&b, &n)) % &n;
        let u = int(&h(&[&pad(&a_pub), &pad(&b_pub)]));
        let server_s = (&a_pub * v.modpow(&u, &n)).modpow(&b, &n);
        let server_k = h(&[&pad(&server_s)]);
        let hxor: Vec<u8> = h(&[&pad(&g)]).iter().zip(h(&[&n.to_bytes_be()])).map(|(x, y)| x ^ y).collect();
        let expect_m1 = h(&[&hxor, &h(&[b"test@example.com"]), salt, &pad(&a_pub), &pad(&b_pub), &server_k]);
        let (m1, m2) = srp_proof("test@example.com", &a, salt, &key, &b_pub).unwrap();
        assert_eq!(m1, expect_m1);
        assert_eq!(m2, h(&[&pad(&a_pub), &m1, &server_k]));
        // s2k_fo feeds the hex digest instead, so it differs.
        assert_ne!(derive_password("parola", salt, 1000, "s2k_fo").unwrap(), key);
        assert!(srp_proof("x", &a, salt, &key, &BigUint::ZERO).is_err());
    }

    #[test]
    fn names_are_composed_and_joined() {
        let it = Item { name: "s\u{0327}ema".into(), extension: Some("pdf".into()), ..Item::default() };
        assert_eq!(it.full_name(), "şema.pdf");
        let it = Item { name: "Klasör".into(), extension: Some(String::new()), kind: "FOLDER".into(), ..Item::default() };
        assert_eq!(it.full_name(), "Klasör");
        assert!(it.dir());
    }

    #[test]
    fn dpapi_round_trip() {
        let secret = b"cookie=1; trust=2";
        let sealed = dpapi::protect(secret).unwrap();
        assert_ne!(&sealed[..], secret);
        assert_eq!(dpapi::unprotect(&sealed).unwrap(), secret);
    }
}
