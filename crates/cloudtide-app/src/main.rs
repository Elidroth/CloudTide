//! CloudTide desktop app: Tauri shell around sync-core. The UI lives in
//! `ui/` (plain HTML/CSS/JS); this file holds settings, OneDrive commands,
//! the schedule watcher and the speed sampler.
#![windows_subsystem = "windows"]

use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use sync_core::limit::{Meter, RateLimit};
use sync_core::icloud;
use sync_core::onedrive::{self, Kind};
use sync_core::ondemand;
use sync_core::sync::{Cloud, Drive, Event, Job, Scope, Want};
use sync_core::{RunState, SyncControl};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Off,
    OnDemand,
    On,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Account {
    connected: bool,
    /// Local folder this account syncs into.
    local: String,
    /// Root folder name -> mode. "" stands for the files in the root itself.
    folders: BTreeMap<String, Mode>,
    /// This account's own limits (KB/s, 0 = none); the overall limits still apply.
    up_kbps: u64,
    down_kbps: u64,
    /// Unit the account's settings tab shows: "kb", "mb" or "" (= "mb").
    up_unit: String,
    down_unit: String,
}

/// Every account, by config key.
const ACCOUNTS: [&str; 3] = ["onedrive", "onedrive_business", "icloud"];

/// One account's limits and meters; they count against the overall ones.
struct Io {
    up: RateLimit,
    down: RateLimit,
    up_meter: Meter,
    down_meter: Meter,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Config {
    setup_done: bool,
    drive_root: String,
    theme: String,
    interval_min: u32,
    up_kbps: u64,
    down_kbps: u64,
    /// Unit the settings page shows for each limit: "kb" or "mb".
    up_unit: String,
    down_unit: String,
    schedule_on: bool,
    /// One entry per day, Monday first; bit h set = syncing allowed in hour h.
    schedule: Vec<u32>,
    start_at_login: bool,
    /// Started with Windows: stay in the tray instead of opening the window.
    start_minimized: bool,
    auto_update: bool,
    /// Side menu icon size: "large" or "small".
    side_icons: String,
    /// Interface language: en, tr, de, fr, it or pt.
    lang: String,
    onedrive: Account,
    onedrive_business: Account,
    icloud: Account,
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        Self {
            setup_done: false,
            drive_root: format!(r"{home}\Drives"),
            theme: "fusion".into(),
            interval_min: 10,
            up_kbps: 0,
            down_kbps: 0,
            up_unit: "mb".into(),
            down_unit: "mb".into(),
            schedule_on: false,
            schedule: vec![ALL_DAY; 7],
            start_at_login: false, // opt-in: enabling registers this exe in the Run key
            start_minimized: true,
            auto_update: true,
            side_icons: "large".into(),
            lang: "en".into(),
            onedrive: Account::default(),
            onedrive_business: Account::default(),
            icloud: Account::default(),
        }
    }
}

#[derive(Serialize, Clone)]
struct LogEntry {
    time: String,
    text: String,
}

struct AppState {
    path: PathBuf,
    cfg: Mutex<Config>,
    /// Pauses every transfer at once ("Tümünü duraklat" and the schedule).
    ctl: SyncControl,
    paused_by_schedule: AtomicBool,
    up: RateLimit,
    down: RateLimit,
    up_meter: Meter,
    down_meter: Meter,
    io: BTreeMap<&'static str, Io>,
    log: Mutex<Vec<LogEntry>>,
    /// What the sync is doing right now; empty when idle.
    /// What each account's sync is doing right now ("label: text"); absent when idle.
    busy: Mutex<BTreeMap<&'static str, String>>,
    /// Transfers of each account's running pass.
    progress: Mutex<BTreeMap<&'static str, sync_core::sync::Progress>>,
    /// "Şimdi eşitle" wakes the sync loop.
    wake: tokio::sync::Notify,
    /// Cloud folder connections of accounts with "İsteğe bağlı" folders;
    /// Explorer can open their placeholders while these live.
    providers: Mutex<BTreeMap<&'static str, ondemand::Provider>>,
    /// The iCloud session, shared so its cookies stay fresh across passes.
    icloud: Mutex<Option<std::sync::Arc<icloud::Client>>>,
    /// Account -> files deleted here that wait for the user's answer.
    ask_delete: Mutex<BTreeMap<String, Vec<String>>>,
    /// Account -> answers not yet carried out: (delete in the cloud too, fetch again).
    answers: Mutex<BTreeMap<String, (Vec<String>, Vec<String>)>>,
}

impl AppState {
    fn log(&self, text: impl Into<String>) {
        let mut log = self.log.lock().unwrap();
        log.insert(0, LogEntry { time: chrono::Local::now().format("%d.%m.%Y %H:%M:%S").to_string(), text: text.into() });
        log.truncate(500);
    }

    fn pause(&self) {
        self.paused_by_schedule.store(false, Ordering::SeqCst);
        self.ctl.pause();
        self.log("Eşitleme elle duraklatıldı");
    }

    fn resume(&self) {
        self.ctl.resume();
        self.log("Eşitleme elle sürdürüldü");
    }

    fn apply_limits(&self, c: &Config) {
        self.up.set(c.up_kbps * 1024);
        self.down.set(c.down_kbps * 1024);
        for (k, io) in &self.io {
            let a = account(c, k);
            io.up.set(a.up_kbps * 1024);
            io.down.set(a.down_kbps * 1024);
        }
    }

    fn write(&self, c: &Config) -> Result<(), String> {
        let json = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(self.path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, json).map_err(|e| format!("Ayarlar kaydedilemedi: {e}"))
    }
}

const ALL_DAY: u32 = (1 << 24) - 1;

/// May syncing run on `weekday` (0 = Monday) at `hour`?
fn allowed(schedule: &[u32], weekday: usize, hour: u32) -> bool {
    schedule.get(weekday).is_none_or(|m| m >> hour & 1 == 1)
}

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize, Clone)]
struct UpdateInfo {
    version: String,
    notes: String,
}

/// Asks the release feed (tauri.conf.json → plugins.updater) whether a newer signed build exists.
#[tauri::command]
async fn check_update(app: AppHandle) -> R<Option<UpdateInfo>> {
    use tauri_plugin_updater::UpdaterExt;
    let found = app.updater().map_err(err)?.check().await.map_err(err)?;
    Ok(found.map(|u| UpdateInfo { version: u.version, notes: u.body.unwrap_or_default() }))
}

/// Downloads the update, checks its signature, runs the installer and restarts.
/// Interrupted transfers resume after the restart, so nothing is lost.
#[tauri::command]
async fn install_update(app: AppHandle) -> R<()> {
    use tauri_plugin_updater::UpdaterExt;
    let Some(update) = app.updater().map_err(err)?.check().await.map_err(err)? else {
        return Err("Güncelleme bulunamadı".into());
    };
    app.state::<AppState>().log(&format!("Güncelleme indiriliyor: {}", update.version));
    update.download_and_install(|_, _| {}, || {}).await.map_err(err)?;
    app.restart()
}

/// Checks a minute after start and then once a day, when the user allows it.
async fn update_loop(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        let on = app.state::<AppState>().cfg.lock().unwrap().auto_update;
        if on {
            if let Ok(Some(u)) = check_update(app.clone()).await {
                app.state::<AppState>().log(&format!("Yeni sürüm var: {}", u.version));
                let _ = app.emit("update-available", u);
            }
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

#[tauri::command]
fn get_config(s: State<AppState>) -> Config {
    s.cfg.lock().unwrap().clone()
}

#[tauri::command]
fn save_config(app: AppHandle, s: State<AppState>, cfg: Config) -> R<()> {
    if cfg.schedule.len() != 7 || cfg.schedule.iter().any(|m| *m > ALL_DAY) {
        return Err("Geçersiz haftalık saat tablosu".into());
    }
    let units = ACCOUNTS.iter().flat_map(|k| [&account(&cfg, k).up_unit, &account(&cfg, k).down_unit]);
    if [&cfg.up_unit, &cfg.down_unit].into_iter().chain(units).any(|u| !matches!(u.as_str(), "kb" | "mb" | "")) {
        return Err("Hız birimi KB veya MB olmalı".into());
    }
    if !matches!(cfg.side_icons.as_str(), "large" | "small") {
        return Err("Bilinmeyen simge boyutu".into());
    }
    if !LANGS.contains(&cfg.lang.as_str()) {
        return Err("Bilinmeyen dil".into());
    }
    if !matches!(cfg.theme.as_str(), "fusion" | "light" | "black") {
        return Err("Bilinmeyen tema".into());
    }
    let autolaunch = app.autolaunch();
    // Enabling again rewrites the Run entry, so older entries get the --minimized argument.
    if cfg.start_at_login || autolaunch.is_enabled().unwrap_or(false) {
        let r = if cfg.start_at_login { autolaunch.enable() } else { autolaunch.disable() };
        r.map_err(|e| format!("Oturum açılınca başlatma ayarlanamadı: {e}"))?;
    }
    s.write(&cfg)?;
    s.apply_limits(&cfg);
    *s.cfg.lock().unwrap() = cfg;
    Ok(())
}

#[tauri::command]
fn get_ask_delete(s: State<AppState>) -> BTreeMap<String, Vec<String>> {
    s.ask_delete.lock().unwrap().clone()
}

/// The user's answer for files deleted here: "both" deletes them in the
/// cloud too; "online" keeps them there and back here as placeholders;
/// "off" keeps them in the cloud and stops syncing them.
#[tauri::command]
fn answer_delete(s: State<AppState>, account: String, paths: Vec<String>, choice: String) -> R<()> {
    if !ACCOUNTS.contains(&account.as_str()) {
        return Err("Bilinmeyen hesap".into());
    }
    let mode = match choice.as_str() {
        "both" => None,
        "online" => Some(Mode::OnDemand),
        "off" => Some(Mode::Off),
        _ => return Err("Bilinmeyen seçim".into()),
    };
    if let Some(mode) = mode {
        let mut cfg = s.cfg.lock().unwrap().clone();
        let folders = &mut account_mut(&mut cfg, &account).folders;
        for p in &paths {
            folders.insert(p.clone(), mode);
        }
        s.write(&cfg)?;
        *s.cfg.lock().unwrap() = cfg;
    }
    let mut answers = s.answers.lock().unwrap();
    let (delete_ok, refetch) = answers.entry(account.clone()).or_default();
    match mode {
        None => delete_ok.extend(paths.iter().cloned()),
        Some(Mode::OnDemand) => refetch.extend(paths.iter().cloned()),
        _ => {}
    }
    drop(answers);
    if let Some(list) = s.ask_delete.lock().unwrap().get_mut(&account) {
        list.retain(|p| !paths.contains(p));
    }
    s.log(match choice.as_str() {
        "both" => format!("{} dosya buluttan da silinecek", paths.len()),
        "online" => format!("{} dosya yalnızca bu bilgisayardan silindi, online kalıyor", paths.len()),
        _ => format!("{} dosya eşitlemeden çıkarıldı, bulutta kalıyor", paths.len()),
    });
    s.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn get_log(s: State<AppState>) -> Vec<LogEntry> {
    s.log.lock().unwrap().clone()
}

#[tauri::command]
fn pause_all(s: State<AppState>) {
    s.pause();
}

#[tauri::command]
fn resume_all(s: State<AppState>) {
    s.resume();
}

// ---------- system tray ----------

/// Tray "Hız sınırı" choices in MB/sn, for both directions; 0 = no limit.
const TRAY_LIMITS: [u64; 7] = [0, 1, 2, 5, 10, 20, 50];

const LANGS: [&str; 6] = ["en", "tr", "de", "fr", "it", "pt"];

/// Tray texts, one column per entry of LANGS.
const TRAY_TEXT: [[&str; 6]; 9] = [
    ["Open CloudTide", "CloudTide'i aç", "CloudTide öffnen", "Ouvrir CloudTide", "Apri CloudTide", "Abrir CloudTide"],
    ["Pause", "Duraklat", "Pausieren", "Pause", "Pausa", "Pausar"],
    ["Resume", "Sürdür", "Fortsetzen", "Reprendre", "Riprendi", "Retomar"],
    ["Sync now", "Şimdi eşitle", "Jetzt synchronisieren", "Synchroniser", "Sincronizza ora", "Sincronizar agora"],
    ["Speed limit (upload and download)", "Hız sınırı (gönderme ve alma)", "Geschwindigkeitslimit (Upload und Download)", "Limite de vitesse (envoi et réception)", "Limite di velocità (invio e ricezione)", "Limite de velocidade (envio e receção)"],
    ["Unlimited", "Sınırsız", "Unbegrenzt", "Illimité", "Illimitato", "Ilimitado"],
    ["Quit", "Çıkış", "Beenden", "Quitter", "Esci", "Sair"],
    ["Paused", "Duraklatıldı", "Pausiert", "En pause", "In pausa", "Em pausa"],
    ["Outside sync hours", "Eşitleme saatleri dışında", "Außerhalb der Synchronisierungszeiten", "Hors des heures de synchronisation", "Fuori orario", "Fora do horário"],
];
const T_OPEN: usize = 0;
const T_PAUSE: usize = 1;
const T_RESUME: usize = 2;
const T_SYNC: usize = 3;
const T_LIMIT: usize = 4;
const T_UNLIMITED: usize = 5;
const T_QUIT: usize = 6;
const T_PAUSED: usize = 7;
const T_SCHEDULE: usize = 8;
const T_SYNCED: [&str; 6] = ["In sync", "Eşitlendi", "Synchron", "Synchronisé", "Sincronizzato", "Sincronizado"];
const T_SYNCING: [&str; 6] = ["Syncing", "Eşitleniyor", "Wird synchronisiert", "Synchronisation", "Sincronizzazione", "A sincronizar"];

fn tray_text(lang: &str, row: usize) -> &'static str {
    TRAY_TEXT[row][LANGS.iter().position(|l| *l == lang).unwrap_or(0)]
}

/// Tray menu items whose text or tick follows the app's state.
struct Tray {
    open: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    sync: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    limit_menu: Submenu<Wry>,
    limits: Vec<CheckMenuItem<Wry>>,
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let open = item("open", "CloudTide'i aç")?;
    let pause = item("pause", "Duraklat")?;
    let sync = item("sync", "Şimdi eşitle")?;
    let quit = item("quit", "Çıkış")?;
    let limits = TRAY_LIMITS
        .iter()
        .map(|mb| {
            let text = if *mb == 0 { "Sınırsız".to_string() } else { format!("{mb} MB/sn") };
            CheckMenuItem::with_id(app, format!("limit-{mb}"), text, true, false, None::<&str>)
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let refs: Vec<&dyn IsMenuItem<Wry>> = limits.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
    let limit_menu = Submenu::with_items(app, "Hız sınırı (gönderme ve alma)", true, &refs)?;
    let sep = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(app, &[&open, &sep()?, &pause, &sync, &limit_menu, &sep()?, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("CloudTide")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| tray_action(app, e.id().as_ref()))
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(Tray { open, pause, sync, quit, limit_menu, limits });
    Ok(())
}

fn tray_action(app: &AppHandle, id: &str) {
    let s = app.state::<AppState>();
    match id {
        "open" => show_main(app),
        "pause" if s.ctl.state() == RunState::Running => s.pause(),
        "pause" => s.resume(),
        "sync" => s.wake.notify_one(),
        "quit" => app.exit(0),
        _ => {
            let Some(mb) = id.strip_prefix("limit-").and_then(|v| v.parse::<u64>().ok()) else { return };
            let mut cfg = s.cfg.lock().unwrap().clone();
            (cfg.up_kbps, cfg.down_kbps) = (mb * 1024, mb * 1024);
            (cfg.up_unit, cfg.down_unit) = ("mb".into(), "mb".into());
            if s.write(&cfg).is_ok() {
                s.apply_limits(&cfg);
                *s.cfg.lock().unwrap() = cfg;
                s.log(if mb == 0 { "Hız sınırı kaldırıldı".into() } else { format!("Hız sınırı: {mb} MB/sn") });
                let _ = app.emit("config-changed", ());
            }
        }
    }
}

/// Keeps the tray's pause text, limit ticks and tooltip in step.
fn update_tray(app: &AppHandle, state: &str) {
    let Some(t) = app.try_state::<Tray>() else { return };
    let (up, down, lang) = {
        let c = app.state::<AppState>().cfg.lock().unwrap().clone();
        (c.up_kbps, c.down_kbps, c.lang)
    };
    let tx = |row| tray_text(&lang, row);
    let _ = t.pause.set_text(tx(if state == "running" { T_PAUSE } else { T_RESUME }));
    let _ = t.open.set_text(tx(T_OPEN));
    let _ = t.sync.set_text(tx(T_SYNC));
    let _ = t.quit.set_text(tx(T_QUIT));
    let _ = t.limit_menu.set_text(tx(T_LIMIT));
    if let Some(first) = t.limits.first() {
        let _ = first.set_text(tx(T_UNLIMITED));
    }
    for (item, mb) in t.limits.iter().zip(TRAY_LIMITS) {
        let _ = item.set_checked(up == mb * 1024 && down == mb * 1024);
    }
}

/// The tray tooltip: one line per connected account, its state and speeds.
fn tray_tooltip(app: &AppHandle, state: &str, working: &BTreeMap<&'static str, String>, speeds: &BTreeMap<&'static str, (u64, u64)>) {
    let Some(icon) = app.tray_by_id("main") else { return };
    let cfg = app.state::<AppState>().cfg.lock().unwrap().clone();
    let li = LANGS.iter().position(|l| *l == cfg.lang).unwrap_or(0);
    let accounts = ONEDRIVES.iter().map(|a| (a.0, a.2)).chain([("icloud", "iCloud")]);
    let mut lines = vec!["CloudTide".to_string()];
    for (key, label) in accounts.filter(|(k, _)| account(&cfg, k).connected) {
        let what = match state {
            "paused" => TRAY_TEXT[T_PAUSED][li],
            "schedule" => TRAY_TEXT[T_SCHEDULE][li],
            _ if working.contains_key(key) => T_SYNCING[li],
            _ => T_SYNCED[li],
        };
        let (up, down) = speeds.get(key).copied().unwrap_or_default();
        lines.push(format!("{label}: {what} ↓{} ↑{}", speed_text(down, li), speed_text(up, li)));
    }
    // Windows shows at most 127 characters of a tray tooltip.
    let text: String = lines.join("\n").chars().take(127).collect();
    let _ = icon.set_tooltip(Some(text));
}

/// "3,5 MB/sn": the decimal mark and "per second" as the app's language writes them.
fn speed_text(bytes: u64, lang: usize) -> String {
    let units = ["B", "KB", "MB", "GB"];
    let (mut v, mut i) = (bytes as f64, 0);
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let n = if i == 0 { format!("{v:.0}") } else { format!("{v:.1}") };
    let n = if LANGS[lang] == "en" { n } else { n.replace('.', ",") };
    format!("{n} {}/{}", units[i], if LANGS[lang] == "tr" { "sn" } else { "s" })
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog().file().blocking_pick_folder().map(|p| p.to_string())
}

#[tauri::command]
fn open_folder(path: String) -> R<()> {
    std::fs::create_dir_all(&path).map_err(err)?;
    std::process::Command::new("explorer").arg(&path).spawn().map_err(err)?;
    Ok(())
}

/// Opens the developer's support page; the address is fixed here, never taken from the page.
/// The support dialog's links; fixed here so the page cannot open other addresses.
#[tauri::command]
fn open_support(link: String) -> R<()> {
    const REPO: &str = "https://github.com/Elidroth/CloudTide";
    let url = match link.as_str() {
        "coffee" => "https://buymeacoffee.com/shindorei".to_string(),
        "star" => REPO.to_string(),
        "bug" | "feature" | "question" => format!("{REPO}/issues/new?template={link}.yml"),
        _ => return Err("bilinmeyen bağlantı".into()),
    };
    onedrive::open_in_browser(&url).map_err(err)
}

/// The OneDrive accounts: config key, sign-in kind, display name.
const ONEDRIVES: [(&str, Kind, &str); 2] =
    [("onedrive", Kind::Personal, "OneDrive"), ("onedrive_business", Kind::Business, "OneDrive İş")];

fn kind(account: &str) -> R<Kind> {
    ONEDRIVES.iter().find(|a| a.0 == account).map(|a| a.1).ok_or_else(|| "Bilinmeyen hesap".into())
}

fn account<'a>(c: &'a Config, key: &str) -> &'a Account {
    match key {
        "onedrive_business" => &c.onedrive_business,
        "icloud" => &c.icloud,
        _ => &c.onedrive,
    }
}

fn account_mut<'a>(c: &'a mut Config, account: &str) -> &'a mut Account {
    match account {
        "onedrive_business" => &mut c.onedrive_business,
        "icloud" => &mut c.icloud,
        _ => &mut c.onedrive,
    }
}

fn icloud_client(s: &AppState) -> R<std::sync::Arc<icloud::Client>> {
    let mut c = s.icloud.lock().unwrap();
    if c.is_none() {
        *c = Some(std::sync::Arc::new(icloud::Client::open().map_err(err)?));
    }
    Ok(c.clone().unwrap())
}

/// Apple ID sign-in. `true` = Apple sent a code to the user's devices.
#[tauri::command]
async fn icloud_sign_in(s: State<'_, AppState>, apple_id: String, password: String) -> R<bool> {
    match icloud::sign_in(&apple_id, &password).await.map_err(|e| format!("{e:#}"))? {
        icloud::Step::NeedsCode => Ok(true),
        icloud::Step::Done => {
            icloud_connected(&s)?;
            Ok(false)
        }
    }
}

#[tauri::command]
async fn icloud_verify(s: State<'_, AppState>, code: String) -> R<()> {
    icloud::verify(&code).await.map_err(|e| format!("{e:#}"))?;
    icloud_connected(&s)
}

fn icloud_connected(s: &AppState) -> R<()> {
    *s.icloud.lock().unwrap() = None;
    set_connected(s, "icloud", true)?;
    s.log("iCloud: oturum açıldı");
    s.wake.notify_one();
    Ok(())
}

fn set_connected(s: &AppState, account: &str, on: bool) -> R<()> {
    let mut cfg = s.cfg.lock().unwrap().clone();
    account_mut(&mut cfg, account).connected = on;
    s.write(&cfg)?;
    *s.cfg.lock().unwrap() = cfg;
    Ok(())
}

/// Signs in through Microsoft's page in the browser. Its URL also goes out
/// as a `signin-url` event, so the page can offer it if no browser opened.
#[tauri::command]
async fn onedrive_sign_in(app: AppHandle, s: State<'_, AppState>, account: String) -> R<()> {
    let emitter = app.clone();
    onedrive::sign_in(kind(&account)?, move |url| {
        let _ = onedrive::open_in_browser(url);
        let _ = emitter.emit("signin-url", url.to_string());
    })
    .await
    .map_err(|e| format!("{e:#}"))?;
    set_connected(&s, &account, true)?;
    s.log("Oturum açıldı");
    s.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn onedrive_sign_out(s: State<AppState>, account: String) -> R<()> {
    if account == "icloud" {
        icloud::sign_out().map_err(err)?;
        *s.icloud.lock().unwrap() = None;
    } else {
        onedrive::sign_out(kind(&account)?).map_err(err)?;
    }
    set_connected(&s, &account, false)?;
    s.log("Oturum kapatıldı; yerel klasöre dokunulmadı");
    Ok(())
}

async fn token(account: &str) -> R<String> {
    onedrive::saved_token(kind(account)?)
        .await
        .map_err(err)?
        .ok_or_else(|| "Oturum yok veya süresi doldu. Yeniden oturum açın.".to_string())
}

#[tauri::command]
async fn onedrive_folders(s: State<'_, AppState>, account: String, path: String) -> R<Vec<(String, bool, bool)>> {
    if account == "icloud" {
        return icloud_client(&s)?.folders(&path).await.map_err(|e| format!("{e:#}"));
    }
    onedrive::folders(onedrive::GRAPH, &token(&account).await?, &path).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn onedrive_quota(s: State<'_, AppState>, account: String) -> R<(u64, u64)> {
    if account == "icloud" {
        return icloud_client(&s)?.quota().await.map_err(|e| format!("{e:#}"));
    }
    onedrive::quota(onedrive::GRAPH, &token(&account).await?).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn sync_now(s: State<AppState>) {
    s.wake.notify_one();
}


fn state_db(account: &str) -> R<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").map_err(err)?;
    Ok(PathBuf::from(base).join("cloudtide").join(format!("{account}.db")))
}

/// Runs a pass over every connected OneDrive, then waits for the interval
/// or "Şimdi eşitle". Pause and the schedule hold it through the shared
/// control; the speed limits and meters are shared the same way.
async fn sync_loop(app: AppHandle) {
    let s = app.state::<AppState>();
    loop {
        let cfg = s.cfg.lock().unwrap().clone();
        let accounts = ONEDRIVES.iter().map(|&(k, kind, l)| (k, Some(kind), l)).chain([("icloud", None, "iCloud")]);
        // Accounts run side by side, so a long OneDrive pass does not hold iCloud back.
        futures_util::future::join_all(accounts.map(|(key, kind, label)| sync_account(&app, &s, &cfg, key, kind, label))).await;
        let wait = Duration::from_secs(u64::from(cfg.interval_min.max(1)) * 60);
        let _ = tokio::time::timeout(wait, s.wake.notified()).await;
    }
}

/// One pass over one account.
async fn sync_account(app: &AppHandle, s: &AppState, cfg: &Config, key: &'static str, kind: Option<Kind>, label: &'static str) {
    let acc = account(cfg, key);
    let io = &s.io[key];
    if !cfg.setup_done || !acc.connected || acc.local.is_empty() {
        return;
    }
    let Ok(db) = state_db(key) else { return };
    let cloud = || -> R<Cloud> {
        Ok(match kind {
            Some(k) => Drive::account(k).into(),
            None => Cloud::ICloud(icloud_client(s)?),
        })
    };
    let drive = match cloud() {
        Ok(d) => d,
        Err(e) => {
            s.log(format!("{label}: eşitleme yapılamadı: {e}"));
            return;
        }
    };
    let want = |m: &Mode| match m {
        Mode::Off => Want::Off,
        Mode::OnDemand => Want::OnDemand,
        Mode::On => Want::On,
    };
    let folders = acc.folders.iter().filter(|(n, _)| !n.is_empty()).map(|(n, m)| (n, want(m)));
    let scope = Scope::new(folders, acc.folders.get("").map_or(Want::Off, want));
    let local = PathBuf::from(&acc.local);
    if scope.uses_on_demand() && !s.providers.lock().unwrap().contains_key(key) {
        match cloud().and_then(|c| ondemand::attach(&local, label, c, io.down.clone(), io.down_meter.clone()).map_err(|e| format!("{e:#}"))) {
            Ok(p) => {
                s.providers.lock().unwrap().insert(key, p);
            }
            Err(e) => s.log(format!("{label}: HATA İsteğe bağlı kullanılamıyor: {e}")),
        }
    }
    let job = Job {
        drive,
        local,
        db,
        scope,
        ctl: s.ctl.clone(),
        up: io.up.clone(),
        down: io.down.clone(),
        up_meter: io.up_meter.clone(),
        down_meter: io.down_meter.clone(),
        delete_ok: Vec::new(),
        refetch: Vec::new(),
    };
    let mut job = job;
    (job.delete_ok, job.refetch) = s.answers.lock().unwrap().get(key).cloned().unwrap_or_default();
    let on = |e: Event| match e {
        Event::Busy(t) => {
            s.busy.lock().unwrap().insert(key, format!("{label}: {t}"));
        }
        Event::Done(t) => s.log(format!("{label}: {t}")),
        Event::Failed(t) => s.log(format!("{label}: HATA {t}")),
        Event::Progress(p) => {
            s.progress.lock().unwrap().insert(key, p);
        }
    };
    let result = job.run(&on).await;
    s.busy.lock().unwrap().remove(key);
    s.progress.lock().unwrap().remove(key);
    match result {
        Ok(r) => {
            if !r.stopped {
                // Carried out (or no longer needed): the answers are used up.
                s.answers.lock().unwrap().remove(key);
                let before = s.ask_delete.lock().unwrap().insert(key.into(), r.ask_delete.clone()).unwrap_or_default();
                let new = r.ask_delete.iter().any(|p| !before.contains(p));
                if new {
                    s.log(format!("{label}: {} dosya bu bilgisayardan silindi, ne yapılacağı soruluyor", r.ask_delete.len()));
                    let _ = app.emit("ask-delete", ());
                    show_main(app);
                }
            }
            let parts: Vec<String> = [
                (r.downloaded, "indirildi"),
                (r.uploaded, "gönderildi"),
                (r.deleted_local + r.deleted_remote, "silindi"),
                (r.conflicts, "çakışma"),
                (r.failed, "hata"),
            ]
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, t)| format!("{n} {t}"))
            .collect();
            if !parts.is_empty() {
                s.log(format!("{label}: eşitleme bitti ({})", parts.join(", ")));
            }
        }
        Err(e) => s.log(format!("{label}: eşitleme yapılamadı: {e:#}")),
    }
}

#[derive(Serialize, Clone)]
struct Tick {
    up: u64,
    down: u64,
    /// "running", "paused" or "schedule" (paused because outside the hours).
    state: &'static str,
    busy: String,
    /// Bytes this second per account: (up, down).
    accounts: BTreeMap<&'static str, (u64, u64)>,
    /// What each busy account is doing.
    working: BTreeMap<&'static str, String>,
    progress: BTreeMap<&'static str, sync_core::sync::Progress>,
}

/// Once a second: apply the schedule window and send the speed sample.
async fn ticker(app: AppHandle) {
    let mut last = (0u64, 0u64);
    let mut last_acct: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
    let mut shown = ""; // the state the tray menu shows
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let s = app.state::<AppState>();
        let now = chrono::Local::now();
        let allowed = {
            let c = s.cfg.lock().unwrap();
            !c.schedule_on || allowed(&c.schedule, now.weekday().num_days_from_monday() as usize, now.hour())
        };
        if !allowed && s.ctl.state() == RunState::Running {
            s.ctl.pause();
            s.paused_by_schedule.store(true, Ordering::SeqCst);
            s.log("Eşitleme saatleri dışında: duraklatıldı");
        } else if allowed && s.paused_by_schedule.swap(false, Ordering::SeqCst) {
            s.ctl.resume();
            s.log("Eşitleme saatleri başladı: sürdürüldü");
        }

        let now = (s.up_meter.total(), s.down_meter.total());
        let state = match s.ctl.state() {
            RunState::Running => "running",
            _ if s.paused_by_schedule.load(Ordering::SeqCst) => "schedule",
            _ => "paused",
        };
        let working: BTreeMap<&'static str, String> = s.busy.lock().unwrap().clone();
        // The status bar shows one line; the first busy account's.
        let busy = working.values().next().cloned().unwrap_or_default();
        if state != shown {
            update_tray(&app, state);
            shown = state;
        }
        let mut accounts = BTreeMap::new();
        for (k, io) in &s.io {
            let t = (io.up_meter.total(), io.down_meter.total());
            let l = last_acct.insert(k, t).unwrap_or(t);
            accounts.insert(*k, (t.0 - l.0, t.1 - l.1));
        }
        tray_tooltip(&app, state, &working, &accounts);
        let _ = app.emit("tick", Tick { up: now.0 - last.0, down: now.1 - last.1, state, busy, accounts, working, progress: s.progress.lock().unwrap().clone() });
        last = now;
    }
}

/// Run by the uninstaller when its "delete the application data" box is
/// ticked: settings, sync state, saved sign-ins and cloud folder
/// registrations go. The synced files themselves stay where they are.
fn purge() {
    for (_, kind, label) in ONEDRIVES {
        let _ = onedrive::sign_out(kind);
        let _ = ondemand::unregister(label);
    }
    let _ = icloud::sign_out();
    let _ = ondemand::unregister("iCloud");
    if let Ok(d) = std::env::var("APPDATA") {
        let _ = std::fs::remove_dir_all(PathBuf::from(d).join("CloudTide"));
    }
    // This folder may be the install folder too: the uninstaller removes the programs.
    let Ok(d) = std::env::var("LOCALAPPDATA") else { return };
    let Ok(items) = std::fs::read_dir(PathBuf::from(d).join("cloudtide")) else { return };
    for p in items.flatten().map(|e| e.path()).filter(|p| p.extension().is_none_or(|x| x != "exe")) {
        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
}

fn main() {
    if std::env::args().any(|a| a == "--purge") {
        return purge();
    }
    tauri::Builder::default()
        // A second copy would sync the same folders twice: show this one instead.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Closing the window keeps CloudTide syncing in the tray; "Çıkış" quits.
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .setup(|app| {
            // shortcut: moves data kept under the app's old name; drop once nobody runs a pre-rename build.
            for (var, old, new) in [("APPDATA", "DriveSync", "CloudTide"), ("LOCALAPPDATA", "drivesync", "cloudtide")] {
                let (old, new) = (PathBuf::from(std::env::var(var)?).join(old), PathBuf::from(std::env::var(var)?).join(new));
                // Entry by entry: something (a test, the CLI) may have made the new folder already.
                if let Ok(items) = std::fs::read_dir(&old) {
                    std::fs::create_dir_all(&new)?;
                    for e in items.flatten() {
                        let to = new.join(e.file_name());
                        if !to.exists() {
                            std::fs::rename(e.path(), to)?;
                        }
                    }
                    let _ = std::fs::remove_dir(&old); // only if now empty
                }
            }
            let path = PathBuf::from(std::env::var("APPDATA")?).join("CloudTide").join("config.json");
            // A broken file must not erase the user's choices: keep it aside.
            let cfg = match std::fs::read_to_string(&path) {
                Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                    let _ = std::fs::rename(&path, path.with_extension("json.bozuk"));
                    Config::default()
                }),
                Err(_) => Config::default(),
            };
            let (up, down, up_meter, down_meter) = (RateLimit::new(0), RateLimit::new(0), Meter::default(), Meter::default());
            let io = ACCOUNTS
                .map(|k| {
                    let io = Io { up: RateLimit::under(&up, 0), down: RateLimit::under(&down, 0), up_meter: Meter::under(&up_meter), down_meter: Meter::under(&down_meter) };
                    (k, io)
                })
                .into_iter()
                .collect();
            // Windows starts it with --minimized; then it may stay in the tray.
            let quiet = std::env::args().any(|a| a == "--minimized") && cfg.start_minimized;
            let state = AppState {
                path,
                cfg: Mutex::new(cfg.clone()),
                ctl: SyncControl::new(),
                paused_by_schedule: AtomicBool::new(false),
                up,
                down,
                up_meter,
                down_meter,
                io,
                log: Mutex::new(Vec::new()),
                busy: Mutex::default(),
                progress: Mutex::default(),
                wake: tokio::sync::Notify::new(),
                providers: Mutex::default(),
                icloud: Mutex::default(),
                ask_delete: Mutex::default(),
                answers: Mutex::default(),
            };
            state.apply_limits(&cfg);
            state.log("CloudTide başlatıldı");
            app.manage(state);
            tauri::async_runtime::spawn(ticker(app.handle().clone()));
            tauri::async_runtime::spawn(sync_loop(app.handle().clone()));
            tauri::async_runtime::spawn(update_loop(app.handle().clone()));
            build_tray(app.handle())?;
            if !quiet {
                show_main(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            icloud_sign_in,
            icloud_verify,
            save_config,
            get_log,
            pause_all,
            resume_all,
            pick_folder,
            open_folder,
            open_support,
            onedrive_sign_in,
            onedrive_sign_out,
            onedrive_folders,
            onedrive_quota,
            sync_now,
            check_update,
            install_update,
            get_ask_delete,
            answer_delete,
        ])
        .run(tauri::generate_context!())
        .expect("CloudTide could not start");
}

#[cfg(test)]
mod tests {
    use super::{ALL_DAY, allowed, speed_text};

    #[test]
    fn tray_speed_text() {
        assert_eq!(speed_text(0, 1), "0 B/sn");
        assert_eq!(speed_text(3_670_016, 1), "3,5 MB/sn");
        assert_eq!(speed_text(3_670_016, 0), "3.5 MB/s");
        assert_eq!(speed_text(874_803, 2), "854,3 KB/s");
    }

    #[test]
    fn weekly_schedule() {
        let night = (0..7).chain(22..24).fold(0u32, |m, h| m | 1 << h); // 22:00-07:00
        let week = [night, night, night, night, night, ALL_DAY, 0]; // Sat all day, Sun never
        assert!(allowed(&week, 0, 23));
        assert!(allowed(&week, 0, 6));
        assert!(!allowed(&week, 0, 7));
        assert!(!allowed(&week, 4, 12));
        assert!(allowed(&week, 5, 12));
        assert!(!allowed(&week, 6, 3));
    }
}
