//! The icon in the notification area: its menu and its tooltip.
use crate::{AppState, ONEDRIVES};
use cloudtide_ui::{Config, Event, State, i18n::LANGS};
use std::collections::BTreeMap;
use std::sync::Arc;
use sync_core::RunState;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Tray "Hız sınırı" choices in MB/sn, for both directions; 0 = no limit.
const TRAY_LIMITS: [u64; 7] = [0, 1, 2, 5, 10, 20, 50];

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


/// What the icon says; the ticker writes it, the main thread shows it.
#[derive(Clone, PartialEq, Default)]
pub struct View {
    paused: bool,
    lang: usize,
    limits: (u64, u64),
    tooltip: String,
}

impl View {
    /// The tooltip has one line per connected account: its state and speeds.
    pub fn new(cfg: &Config, state: State, working: &BTreeMap<&'static str, String>, speeds: &BTreeMap<&'static str, (u64, u64)>) -> Self {
        let lang = LANGS.iter().position(|l| l.0 == cfg.lang).unwrap_or(0);
        let accounts = ONEDRIVES.iter().map(|a| (a.0, a.2)).chain([("icloud", "iCloud")]);
        let mut lines = vec!["CloudTide".to_string()];
        for (key, label) in accounts.filter(|(k, _)| cfg.account(k).connected) {
            let what = match state {
                State::Paused => TRAY_TEXT[T_PAUSED][lang],
                State::Schedule => TRAY_TEXT[T_SCHEDULE][lang],
                _ if working.contains_key(key) => T_SYNCING[lang],
                _ => T_SYNCED[lang],
            };
            let (up, down) = speeds.get(key).copied().unwrap_or_default();
            lines.push(format!("{label}: {what} ↓{} ↑{}", speed_text(down, lang), speed_text(up, lang)));
        }
        // Windows shows at most 127 characters of a tray tooltip.
        let tooltip = lines.join("\n").chars().take(127).collect();
        Self { paused: state != State::Running, lang, limits: (cfg.up_kbps, cfg.down_kbps), tooltip }
    }
}

pub struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    pause: MenuItem,
    sync: MenuItem,
    quit: MenuItem,
    limit_menu: Submenu,
    limits: Vec<CheckMenuItem>,
    shown: View,
}

/// The app icon as pixels, width and height.
pub fn icon_rgba() -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(include_bytes!("../icons/icon.png")).expect("app icon").thumbnail(64, 64).into_rgba8();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

impl Tray {
    /// Must run on the main thread, inside its message loop.
    pub fn new(s: &Arc<AppState>) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let item = |id: &str| MenuItem::with_id(id, "", true, None);
        let (open, pause, sync, quit) = (item("open"), item("pause"), item("sync"), item("quit"));
        let limits: Vec<_> = TRAY_LIMITS.iter().map(|mb| CheckMenuItem::with_id(format!("limit-{mb}"), format!("{mb} MB/s"), true, false, None)).collect();
        let refs: Vec<&dyn IsMenuItem> = limits.iter().map(|i| i as &dyn IsMenuItem).collect();
        let limit_menu = Submenu::with_items("", true, &refs)?;
        let sep = PredefinedMenuItem::separator;
        let menu = Menu::with_items(&[&open, &sep(), &pause, &sync, &limit_menu, &sep(), &quit])?;
        let (rgba, w, h) = icon_rgba();
        let icon = TrayIconBuilder::new().with_icon(Icon::from_rgba(rgba, w, h)?).with_menu(Box::new(menu)).with_menu_on_left_click(false).build()?;
        let state = s.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| action(&state, e.id().as_ref()))));
        let state = s.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                state.emit(Event::Show);
            }
        }));
        let mut tray = Self { icon, open, pause, sync, quit, limit_menu, limits, shown: View::default() };
        tray.show(&s.tray.lock().unwrap());
        Ok(tray)
    }

    pub fn show(&mut self, v: &View) {
        if *v == self.shown {
            return;
        }
        let _ = self.icon.set_tooltip(Some(&v.tooltip));
        let old = std::mem::replace(&mut self.shown, v.clone());
        // An open menu flickers when its items are set: only on a real change.
        if (old.paused, old.lang, old.limits) == (v.paused, v.lang, v.limits) && !old.tooltip.is_empty() {
            return;
        }
        let tx = |row: usize| TRAY_TEXT[row][v.lang];
        self.open.set_text(tx(T_OPEN));
        self.pause.set_text(tx(if v.paused { T_RESUME } else { T_PAUSE }));
        self.sync.set_text(tx(T_SYNC));
        self.quit.set_text(tx(T_QUIT));
        self.limit_menu.set_text(tx(T_LIMIT));
        for (item, mb) in self.limits.iter().zip(TRAY_LIMITS) {
            item.set_text(if mb == 0 { tx(T_UNLIMITED).to_string() } else { format!("{mb} MB/{}", if LANGS[v.lang].0 == "tr" { "sn" } else { "s" }) });
            item.set_checked(v.limits == (mb * 1024, mb * 1024));
        }
    }
}

fn action(s: &AppState, id: &str) {
    match id {
        "open" => s.emit(Event::Show),
        "pause" if s.ctl.state() == RunState::Running => s.pause(),
        "pause" => s.resume(),
        "sync" => s.wake.notify_one(),
        "quit" => s.quit(),
        _ => {
            let Some(mb) = id.strip_prefix("limit-").and_then(|v| v.parse::<u64>().ok()) else { return };
            let mut cfg = s.cfg.lock().unwrap().clone();
            (cfg.up_kbps, cfg.down_kbps) = (mb * 1024, mb * 1024);
            (cfg.up_unit, cfg.down_unit) = ("mb".into(), "mb".into());
            if s.write(&cfg).is_ok() {
                s.apply_limits(&cfg);
                *s.cfg.lock().unwrap() = cfg;
                s.log(if mb == 0 { "Hız sınırı kaldırıldı".into() } else { format!("Hız sınırı: {mb} MB/sn") });
                s.emit(Event::ConfigChanged);
            }
        }
    }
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
    let n = if LANGS[lang].0 == "en" { n } else { n.replace('.', ",") };
    format!("{n} {}/{}", units[i], if LANGS[lang].0 == "tr" { "sn" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_speed_text() {
        assert_eq!(speed_text(0, 1), "0 B/sn");
        assert_eq!(speed_text(3_670_016, 1), "3,5 MB/sn");
        assert_eq!(speed_text(3_670_016, 0), "3.5 MB/s");
        assert_eq!(speed_text(874_803, 2), "854,3 KB/s");
    }
}
