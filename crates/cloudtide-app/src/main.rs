//! CloudTide desktop app: runs sync-core and shows cloudtide-ui. This file
//! holds settings, account commands, the schedule watcher and the speed
//! sampler; `tray`, `update` and `win` hold what talks to Windows.
#![windows_subsystem = "windows"]

mod tray;
mod update;
mod win;

use chrono::{Datelike, Timelike};
use cloudtide_ui::{ACCOUNTS, ALL_DAY, Backend, Config, Item, LogEntry, Mode, R, Request, State, Tick, allowed, i18n::LANGS};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;
use sync_core::icloud;
use sync_core::limit::{Meter, RateLimit};
use sync_core::ondemand;
use sync_core::onedrive::{self, Kind};
use sync_core::sync::{Cloud, Drive, Event, Job, Scope, Want};
use sync_core::{RunState, SyncControl};

/// One account's limits and meters; they count against the overall ones.
struct Io {
    up: RateLimit,
    down: RateLimit,
    up_meter: Meter,
    down_meter: Meter,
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
    /// What each account's sync is doing right now ("label: text"); absent when idle.
    busy: Mutex<BTreeMap<&'static str, String>>,
    /// Transfers of each account's running pass.
    progress: Mutex<BTreeMap<&'static str, cloudtide_ui::Progress>>,
    /// "Şimdi eşitle" wakes the sync loop.
    wake: tokio::sync::Notify,
    /// Cloud folder connections of accounts with "İsteğe bağlı" folders;
    /// Explorer can open their placeholders while these live.
    providers: Mutex<BTreeMap<&'static str, ondemand::Provider>>,
    /// The iCloud session, shared so its cookies stay fresh across passes.
    icloud: Mutex<Option<Arc<icloud::Client>>>,
    /// Account -> files deleted here that wait for the user's answer.
    ask_delete: Mutex<BTreeMap<String, Vec<String>>>,
    /// Account -> answers not yet carried out: (delete in the cloud too, fetch again).
    answers: Mutex<BTreeMap<String, (Vec<String>, Vec<String>)>>,
    /// To the interface; the context wakes it, also while its window is hidden.
    events: mpsc::Sender<cloudtide_ui::Event>,
    ui: OnceLock<egui::Context>,
    tray: Mutex<tray::View>,
    quit: AtomicBool,
}

impl AppState {
    fn emit(&self, e: cloudtide_ui::Event) {
        let _ = self.events.send(e);
        self.wake_ui();
    }

    fn wake_ui(&self) {
        if let Some(ctx) = self.ui.get() {
            ctx.request_repaint();
        }
    }

    /// Ends the app from the interface's thread, which owns the tray icon.
    fn quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
        self.wake_ui();
    }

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
            let a = c.account(k);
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

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Checks a minute after start and then once a day, when the user allows it.
async fn update_loop(s: Arc<AppState>) {
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        let on = s.cfg.lock().unwrap().auto_update;
        if on && let Ok(Some(u)) = update::check().await {
            s.log(format!("Yeni sürüm var: {}", u.version));
            s.emit(cloudtide_ui::Event::UpdateFound(u.version));
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

fn save_config(s: &AppState, cfg: Config) -> R<()> {
    if cfg.schedule.len() != 7 || cfg.schedule.iter().any(|m| *m > ALL_DAY) {
        return Err("Geçersiz haftalık saat tablosu".into());
    }
    let autolaunch = win::autolaunch()?;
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

/// The user's answer for files deleted here: "both" deletes them in the
/// cloud too; "online" keeps them there and back here as placeholders;
/// "off" keeps them in the cloud and stops syncing them.
fn answer_delete(s: &AppState, account: &str, paths: Vec<String>, choice: &str) -> R<()> {
    if !ACCOUNTS.contains(&account) {
        return Err("Bilinmeyen hesap".into());
    }
    let mode = match choice {
        "both" => None,
        "online" => Some(Mode::OnDemand),
        "off" => Some(Mode::Off),
        _ => return Err("Bilinmeyen seçim".into()),
    };
    if let Some(mode) = mode {
        let mut cfg = s.cfg.lock().unwrap().clone();
        let folders = &mut cfg.account_mut(account).folders;
        for p in &paths {
            folders.insert(p.clone(), mode);
        }
        s.write(&cfg)?;
        *s.cfg.lock().unwrap() = cfg;
    }
    let mut answers = s.answers.lock().unwrap();
    let (delete_ok, refetch) = answers.entry(account.into()).or_default();
    match mode {
        None => delete_ok.extend(paths.iter().cloned()),
        Some(Mode::OnDemand) => refetch.extend(paths.iter().cloned()),
        _ => {}
    }
    drop(answers);
    if let Some(list) = s.ask_delete.lock().unwrap().get_mut(account) {
        list.retain(|p| !paths.contains(p));
    }
    s.log(match choice {
        "both" => format!("{} dosya buluttan da silinecek", paths.len()),
        "online" => format!("{} dosya yalnızca bu bilgisayardan silindi, online kalıyor", paths.len()),
        _ => format!("{} dosya eşitlemeden çıkarıldı, bulutta kalıyor", paths.len()),
    });
    s.wake.notify_one();
    Ok(())
}

fn open_folder(path: &str) -> R<()> {
    std::fs::create_dir_all(path).map_err(err)?;
    std::process::Command::new("explorer").arg(path).spawn().map_err(err)?;
    Ok(())
}

/// The support page's links.
fn open_support(link: &str) -> R<()> {
    const REPO: &str = "https://github.com/Elidroth/CloudTide";
    let url = match link {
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

fn icloud_client(s: &AppState) -> R<Arc<icloud::Client>> {
    let mut c = s.icloud.lock().unwrap();
    if c.is_none() {
        *c = Some(Arc::new(icloud::Client::open().map_err(err)?));
    }
    Ok(c.clone().unwrap())
}

/// Apple ID sign-in. `true` = Apple sent a code to the user's devices.
async fn icloud_sign_in(s: &AppState, apple_id: &str, password: &str) -> R<bool> {
    match icloud::sign_in(apple_id, password).await.map_err(|e| format!("{e:#}"))? {
        icloud::Step::NeedsCode => Ok(true),
        icloud::Step::Done => {
            icloud_connected(s)?;
            Ok(false)
        }
    }
}

async fn icloud_verify(s: &AppState, code: &str) -> R<()> {
    icloud::verify(code).await.map_err(|e| format!("{e:#}"))?;
    icloud_connected(s)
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
    cfg.account_mut(account).connected = on;
    s.write(&cfg)?;
    *s.cfg.lock().unwrap() = cfg;
    Ok(())
}

/// Signs in through Microsoft's page in the browser. Its URL also goes to the
/// interface, so it can offer the link if no browser opened.
async fn onedrive_sign_in(s: &Arc<AppState>, account: &str) -> R<()> {
    let ui = s.clone();
    onedrive::sign_in(kind(account)?, move |url| {
        let _ = onedrive::open_in_browser(url);
        ui.emit(cloudtide_ui::Event::SigninUrl(url.to_string()));
    })
    .await
    .map_err(|e| format!("{e:#}"))?;
    set_connected(s, account, true)?;
    s.log("Oturum açıldı");
    s.wake.notify_one();
    Ok(())
}

fn sign_out(s: &AppState, account: &str) -> R<()> {
    if account == "icloud" {
        icloud::sign_out().map_err(err)?;
        *s.icloud.lock().unwrap() = None;
    } else {
        onedrive::sign_out(kind(account)?).map_err(err)?;
    }
    set_connected(s, account, false)?;
    s.log("Oturum kapatıldı; yerel klasöre dokunulmadı");
    Ok(())
}

async fn token(account: &str) -> R<String> {
    onedrive::saved_token(kind(account)?)
        .await
        .map_err(err)?
        .ok_or_else(|| "Oturum yok veya süresi doldu. Yeniden oturum açın.".to_string())
}

async fn folders(s: &AppState, account: &str, path: &str) -> R<Vec<Item>> {
    if account == "icloud" {
        return icloud_client(s)?.folders(path).await.map_err(|e| format!("{e:#}"));
    }
    onedrive::folders(onedrive::GRAPH, &token(account).await?, path).await.map_err(|e| format!("{e:#}"))
}

async fn quota(s: &AppState, account: &str) -> R<(u64, u64)> {
    if account == "icloud" {
        return icloud_client(s)?.quota().await.map_err(|e| format!("{e:#}"));
    }
    onedrive::quota(onedrive::GRAPH, &token(account).await?).await.map_err(|e| format!("{e:#}"))
}

fn state_db(account: &str) -> R<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").map_err(err)?;
    Ok(PathBuf::from(base).join("cloudtide").join(format!("{account}.db")))
}

/// Runs a pass over every connected OneDrive, then waits for the interval
/// or "Şimdi eşitle". Pause and the schedule hold it through the shared
/// control; the speed limits and meters are shared the same way.
async fn sync_loop(s: Arc<AppState>) {
    loop {
        let cfg = s.cfg.lock().unwrap().clone();
        let accounts = ONEDRIVES.iter().map(|&(k, kind, l)| (k, Some(kind), l)).chain([("icloud", None, "iCloud")]);
        // Accounts run side by side, so a long OneDrive pass does not hold iCloud back.
        futures_util::future::join_all(accounts.map(|(key, kind, label)| sync_account(&s, &cfg, key, kind, label))).await;
        let wait = Duration::from_secs(u64::from(cfg.interval_min.max(1)) * 60);
        let _ = tokio::time::timeout(wait, s.wake.notified()).await;
    }
}

/// One pass over one account.
async fn sync_account(s: &AppState, cfg: &Config, key: &'static str, kind: Option<Kind>, label: &'static str) {
    let acc = cfg.account(key);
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
            let p = cloudtide_ui::Progress { files: p.files, bytes: p.bytes, done_files: p.done_files, done_bytes: p.done_bytes };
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
                    s.emit(cloudtide_ui::Event::AskDelete);
                    s.emit(cloudtide_ui::Event::Show);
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

/// Once a second: apply the schedule window and send the speed sample.
async fn ticker(s: Arc<AppState>) {
    let mut last = (0u64, 0u64);
    let mut last_acct: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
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
            RunState::Running => State::Running,
            _ if s.paused_by_schedule.load(Ordering::SeqCst) => State::Schedule,
            _ => State::Paused,
        };
        let working: BTreeMap<&'static str, String> = s.busy.lock().unwrap().clone();
        let mut accounts = BTreeMap::new();
        for (k, io) in &s.io {
            let t = (io.up_meter.total(), io.down_meter.total());
            let l = last_acct.insert(k, t).unwrap_or(t);
            accounts.insert(*k, (t.0 - l.0, t.1 - l.1));
        }
        {
            let cfg = s.cfg.lock().unwrap();
            *s.tray.lock().unwrap() = tray::View::new(&cfg, state, &working, &accounts);
        }
        let progress = s.progress.lock().unwrap().clone();
        s.emit(cloudtide_ui::Event::Tick(Tick { up: now.0 - last.0, down: now.1 - last.1, state, accounts, working, progress }));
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

/// What the interface asks for; slow work runs on the runtime's threads.
struct Commands {
    s: Arc<AppState>,
    rt: tokio::runtime::Handle,
}

impl Backend for Commands {
    fn config(&self) -> Config {
        self.s.cfg.lock().unwrap().clone()
    }
    fn save_config(&self, cfg: Config) -> R<()> {
        save_config(&self.s, cfg)
    }
    fn log(&self) -> Vec<LogEntry> {
        self.s.log.lock().unwrap().clone()
    }
    fn pause(&self) {
        self.s.pause();
    }
    fn resume(&self) {
        self.s.resume();
    }
    fn sync_now(&self) {
        self.s.wake.notify_one();
    }
    fn ask_delete(&self) -> BTreeMap<String, Vec<String>> {
        self.s.ask_delete.lock().unwrap().clone()
    }
    fn answer_delete(&self, account: &str, paths: Vec<String>, choice: &str) -> R<()> {
        answer_delete(&self.s, account, paths, choice)
    }
    fn sign_out(&self, account: &str) -> R<()> {
        sign_out(&self.s, account)
    }
    fn open_folder(&self, path: &str) -> R<()> {
        open_folder(path)
    }
    fn open_support(&self, link: &str) -> R<()> {
        open_support(link)
    }
    fn work_area(&self) -> Option<[f32; 4]> {
        win::work_area()
    }
    fn start(&self, request: Request) {
        use cloudtide_ui::Event as E;
        let s = self.s.clone();
        self.rt.spawn(async move {
            let e = match request {
                Request::PickFolder => {
                    let path = tokio::task::spawn_blocking(|| rfd::FileDialog::new().pick_folder()).await.ok().flatten();
                    E::Folder(path.map(|p| p.display().to_string()))
                }
                Request::SignIn(k) => E::SignedIn(k, onedrive_sign_in(&s, k).await),
                Request::AppleSignIn { id, password } => match icloud_sign_in(&s, &id, &password).await {
                    Ok(true) => E::AppleNeedsCode,
                    r => E::SignedIn("icloud", r.map(|_| ())),
                },
                Request::AppleCode(code) => E::SignedIn("icloud", icloud_verify(&s, &code).await),
                Request::Items(k, path) => {
                    let r = folders(&s, k, &path).await;
                    E::Items(k, path, r)
                }
                Request::Quota(k) => E::Quota(k, quota(&s, k).await.ok()),
                Request::CheckUpdate => E::UpdateChecked(update::check().await.map(|u| u.map(|u| u.version))),
                Request::InstallUpdate => match update::install(|v| s.log(format!("Güncelleme indiriliyor: {v}"))).await {
                    // Interrupted transfers resume after the restart, so nothing is lost.
                    Ok(()) => return s.quit(),
                    Err(e) => E::InstallFailed(e),
                },
            };
            s.emit(e);
        });
    }
}

/// The window and the tray icon, both on the main thread.
struct Shell {
    app: cloudtide_ui::App,
    s: Arc<AppState>,
    tray: Option<tray::Tray>,
}

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.s.quit.load(Ordering::SeqCst) {
            self.tray = None; // takes the icon away before the process ends
            std::process::exit(0);
        }
        if let Some(t) = &mut self.tray {
            t.show(&self.s.tray.lock().unwrap());
        }
        self.app.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.app.show(ui);
    }
}

/// shortcut: moves data kept under the app's old name; drop once nobody runs a pre-rename build.
fn move_old_data() -> std::io::Result<()> {
    for (var, old, new) in [("APPDATA", "DriveSync", "CloudTide"), ("LOCALAPPDATA", "drivesync", "cloudtide")] {
        let Ok(base) = std::env::var(var).map(PathBuf::from) else { continue };
        let (old, new) = (base.join(old), base.join(new));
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
    Ok(())
}

fn load_config(path: &std::path::Path) -> Config {
    // A broken file must not erase the user's choices: keep it aside.
    let mut cfg = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = std::fs::rename(path, path.with_extension("json.bozuk"));
            Config::default()
        }),
        Err(_) => Config::default(),
    };
    // Themes and languages this version does not know; "fusion" was 0.1's default.
    if cfg.theme != "light" {
        cfg.theme = "black".into();
    }
    if !LANGS.iter().any(|l| l.0 == cfg.lang) {
        cfg.lang = "en".into();
    }
    cfg.schedule.resize(7, ALL_DAY);
    cfg
}

fn run() -> R<()> {
    move_old_data().map_err(err)?;
    let path = PathBuf::from(std::env::var("APPDATA").map_err(err)?).join("CloudTide").join("config.json");
    let cfg = load_config(&path);
    let (up, down, up_meter, down_meter) = (RateLimit::new(0), RateLimit::new(0), Meter::default(), Meter::default());
    let io = ACCOUNTS
        .map(|k| {
            let io = Io { up: RateLimit::under(&up, 0), down: RateLimit::under(&down, 0), up_meter: Meter::under(&up_meter), down_meter: Meter::under(&down_meter) };
            (k, io)
        })
        .into();
    // Windows starts it with --minimized; then it may stay in the tray.
    let quiet = std::env::args().any(|a| a == "--minimized") && cfg.start_minimized;
    let (events, rx) = mpsc::channel();
    let s = Arc::new(AppState {
        path,
        ctl: SyncControl::new(),
        paused_by_schedule: AtomicBool::new(false),
        up,
        down,
        up_meter,
        down_meter,
        io,
        log: Mutex::default(),
        busy: Mutex::default(),
        progress: Mutex::default(),
        wake: tokio::sync::Notify::new(),
        providers: Mutex::default(),
        icloud: Mutex::default(),
        ask_delete: Mutex::default(),
        answers: Mutex::default(),
        events,
        ui: OnceLock::new(),
        tray: Mutex::new(tray::View::new(&cfg, State::Running, &BTreeMap::new(), &BTreeMap::new())),
        quit: AtomicBool::new(false),
        cfg: Mutex::new(cfg.clone()),
    });
    s.apply_limits(&cfg);
    s.log("CloudTide başlatıldı");

    let rt = tokio::runtime::Runtime::new().map_err(err)?;
    rt.spawn(ticker(s.clone()));
    rt.spawn(sync_loop(s.clone()));
    rt.spawn(update_loop(s.clone()));
    let again = s.clone();
    win::on_second_start(move || again.emit(cloudtide_ui::Event::Show));

    let icon = tray::icon_rgba();
    let options = eframe::NativeOptions {
        // Hidden until `Show`: the interface places the window first.
        viewport: egui::ViewportBuilder::default()
            .with_title("CloudTide")
            .with_inner_size([400.0, 768.0])
            .with_decorations(false)
            .with_visible(false)
            .with_icon(egui::IconData { rgba: icon.0, width: icon.1, height: icon.2 }),
        ..Default::default()
    };
    let rt = rt.handle().clone();
    eframe::run_native(
        "CloudTide",
        options,
        Box::new(move |cc| {
            win::round_corners(cc);
            let _ = s.ui.set(cc.egui_ctx.clone());
            let tray = tray::Tray::new(&s)?;
            let app = cloudtide_ui::App::new(&cc.egui_ctx, Box::new(Commands { s: s.clone(), rt }), rx, update::VERSION);
            if !quiet {
                s.emit(cloudtide_ui::Event::Show);
            }
            Ok(Box::new(Shell { app, s, tray: Some(tray) }))
        }),
    )
    .map_err(err)
}

fn main() {
    if std::env::args().any(|a| a == "--purge") {
        return purge();
    }
    // A second copy would sync the same folders twice: show the first one instead.
    if !win::first_copy() {
        return;
    }
    win::remove_webview_cache();
    if let Err(e) = run() {
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("CloudTide").set_description(format!("CloudTide could not start.\n\n{e}")).show();
    }
}
