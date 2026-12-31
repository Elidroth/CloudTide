//! CloudTide's interface, drawn with egui. It knows nothing about Windows or
//! the sync engine: the app implements `Backend` and sends `Event`s.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod app;
pub mod i18n;
mod icons;
mod pages;
mod widgets;

pub use app::App;

pub type R<T> = Result<T, String>;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    OnDemand,
    On,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Account {
    pub connected: bool,
    /// Local folder this account syncs into.
    pub local: String,
    /// Root folder name -> mode. "" stands for the files in the root itself.
    pub folders: BTreeMap<String, Mode>,
    /// This account's own limits (KB/s, 0 = none); the overall limits still apply.
    pub up_kbps: u64,
    pub down_kbps: u64,
    /// Unit the account's settings tab shows: "kb", "mb" or "" (= "mb").
    pub up_unit: String,
    pub down_unit: String,
}

/// Every account, by config key.
pub const ACCOUNTS: [&str; 3] = ["onedrive", "onedrive_business", "icloud"];

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub setup_done: bool,
    pub drive_root: String,
    /// "black" or "light".
    pub theme: String,
    pub interval_min: u32,
    pub up_kbps: u64,
    pub down_kbps: u64,
    /// Unit the settings page shows for each limit: "kb" or "mb".
    pub up_unit: String,
    pub down_unit: String,
    pub schedule_on: bool,
    /// One entry per day, Monday first; bit h set = syncing allowed in hour h.
    pub schedule: Vec<u32>,
    pub start_at_login: bool,
    /// Started with Windows: stay in the tray instead of opening the window.
    pub start_minimized: bool,
    pub auto_update: bool,
    /// Interface language: en, tr, de, fr, it or pt.
    pub lang: String,
    pub onedrive: Account,
    pub onedrive_business: Account,
    pub icloud: Account,
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        Self {
            setup_done: false,
            drive_root: format!(r"{home}\Drives"),
            theme: "black".into(),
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
            lang: "en".into(),
            onedrive: Account::default(),
            onedrive_business: Account::default(),
            icloud: Account::default(),
        }
    }
}

impl Config {
    pub fn account(&self, key: &str) -> &Account {
        match key {
            "onedrive_business" => &self.onedrive_business,
            "icloud" => &self.icloud,
            _ => &self.onedrive,
        }
    }

    pub fn account_mut(&mut self, key: &str) -> &mut Account {
        match key {
            "onedrive_business" => &mut self.onedrive_business,
            "icloud" => &mut self.icloud,
            _ => &mut self.onedrive,
        }
    }
}

pub const ALL_DAY: u32 = (1 << 24) - 1;

/// May syncing run on `weekday` (0 = Monday) at `hour`?
pub fn allowed(schedule: &[u32], weekday: usize, hour: u32) -> bool {
    schedule.get(weekday).is_none_or(|m| m >> hour & 1 == 1)
}

#[derive(Clone)]
pub struct LogEntry {
    /// "dd.mm.yyyy hh:mm:ss"
    pub time: String,
    pub text: String,
}

#[derive(Default, Clone, Copy)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
    pub done_files: u64,
    pub done_bytes: u64,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    #[default]
    Running,
    Paused,
    /// Paused because outside the hours.
    Schedule,
}

/// Sent once a second.
#[derive(Default, Clone)]
pub struct Tick {
    /// Bytes this second.
    pub up: u64,
    pub down: u64,
    pub state: State,
    /// Bytes this second per account: (up, down).
    pub accounts: BTreeMap<&'static str, (u64, u64)>,
    /// What each busy account is doing ("label: text").
    pub working: BTreeMap<&'static str, String>,
    pub progress: BTreeMap<&'static str, Progress>,
}

/// Name, has subfolders, is a folder.
pub type Item = (String, bool, bool);

/// Work that takes a while; the answer comes back as the `Event` named here.
pub enum Request {
    /// -> `Folder`
    PickFolder,
    /// -> `SigninUrl`, then `SignedIn`
    SignIn(&'static str),
    /// -> `AppleNeedsCode` or `SignedIn`
    AppleSignIn { id: String, password: String },
    /// -> `SignedIn`
    AppleCode(String),
    /// -> `Items`
    Items(&'static str, String),
    /// -> `Quota`
    Quota(&'static str),
    /// -> `UpdateChecked`
    CheckUpdate,
    /// Restarts the app, or -> `InstallFailed`
    InstallUpdate,
}

pub enum Event {
    Tick(Tick),
    /// Open the window (tray click, second start).
    Show,
    /// New files wait for the user's answer.
    AskDelete,
    /// The settings changed outside the interface (tray menu).
    ConfigChanged,
    Folder(Option<String>),
    SigninUrl(String),
    AppleNeedsCode,
    SignedIn(&'static str, R<()>),
    Items(&'static str, String, R<Vec<Item>>),
    Quota(&'static str, Option<(u64, u64)>),
    /// The daily check found this version.
    UpdateFound(String),
    UpdateChecked(R<Option<String>>),
    InstallFailed(String),
}

pub trait Backend {
    fn config(&self) -> Config;
    fn save_config(&self, cfg: Config) -> R<()>;
    fn log(&self) -> Vec<LogEntry>;
    fn pause(&self);
    fn resume(&self);
    fn sync_now(&self);
    /// Account -> files deleted here that wait for an answer.
    fn ask_delete(&self) -> BTreeMap<String, Vec<String>>;
    /// `choice`: "both", "online" or "off".
    fn answer_delete(&self, account: &str, paths: Vec<String>, choice: &str) -> R<()>;
    fn sign_out(&self, account: &str) -> R<()>;
    fn open_folder(&self, path: &str) -> R<()>;
    /// `link`: "coffee", "star", "bug", "feature" or "question".
    fn open_support(&self, link: &str) -> R<()>;
    fn start(&self, request: Request);
    /// The screen without the taskbar, in physical pixels: x, y, width, height.
    fn work_area(&self) -> Option<[f32; 4]>;
}

#[cfg(test)]
mod tests {
    use super::*;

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
