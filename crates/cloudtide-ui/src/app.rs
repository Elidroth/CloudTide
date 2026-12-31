//! State, the window (small tray panel or wide window) and the home column.
use crate::i18n::{split_label, t, te, tv};
use crate::widgets::*;
use crate::{icons, *};
use chrono::{Datelike, Timelike};
use egui::{Align, Layout, Pos2, Rect, ScrollArea, Sense, Ui, UiBuilder, ViewportCommand, WidgetInfo, Role, pos2, vec2};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::mpsc::Receiver;
use std::time::Instant;

pub const SAMPLES: usize = 120;
const PANEL: egui::Vec2 = vec2(400.0, 768.0);
const WIDE: egui::Vec2 = vec2(1024.0, 768.0);
const HEAD: f32 = 46.0;
const NAV: f32 = 58.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    General,
    Folders,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Home,
    Activity,
    Account(&'static str, Tab),
    Settings,
}

/// Something the user has to finish or close before going on.
#[derive(Clone, Copy, PartialEq)]
pub enum Overlay {
    Wizard,
    SignIn(&'static str),
    SignOut(&'static str),
    Support,
    /// Files deleted here; true = the second question.
    Ask(bool),
}

#[derive(Default)]
pub struct Wizard {
    pub step: usize,
    pub acct: &'static str,
    pub root: String,
    pub local: String,
    pub touched: bool,
    pub modes: BTreeMap<String, Mode>,
}

#[derive(Default)]
pub struct SignIn {
    pub busy: Option<Instant>,
    pub url: Option<String>,
    pub needs_code: bool,
    pub id: String,
    pub password: String,
    pub code: String,
    pub err: String,
}

/// What a picked folder is for.
#[derive(Clone, Copy)]
pub enum Pick {
    Root,
    WizardLocal,
    Local(&'static str),
}

pub struct App {
    pub b: Box<dyn Backend>,
    rx: Receiver<Event>,
    pub version: String,
    pub cfg: Config,
    pub p: Pal,
    pub page: Page,
    pub overlay: Option<Overlay>,
    pub wide: bool,
    max: bool,
    pub tick: Tick,
    tick_at: Instant,
    /// Last speeds per second (up, down); "" = all accounts.
    pub samples: HashMap<&'static str, VecDeque<(u64, u64)>>,
    pub graph_max: f32,
    pub log: Vec<LogEntry>,
    pub quota: HashMap<&'static str, (u64, u64)>,
    /// (account, path) -> its folders, None while loading.
    pub items: HashMap<(&'static str, String), Option<R<Vec<Item>>>>,
    pub expanded: HashSet<(&'static str, String)>,
    pub picked: BTreeSet<(&'static str, String)>,
    pub anchor: Option<String>,
    pub manual: HashSet<(&'static str, bool)>,
    pub paint: Option<bool>,
    pub pick: Option<Pick>,
    pub wiz: Wizard,
    pub sign: SignIn,
    pub asks: BTreeMap<String, Vec<String>>,
    pub update: Option<String>,
    pub updating: bool,
    toast: Option<(String, Instant)>,
}

pub fn acct_name(lang: &str, k: &str) -> String {
    match k {
        "onedrive_business" => t(lang, "OneDrive İş"),
        "icloud" => "iCloud Drive".into(),
        _ => "OneDrive".into(),
    }
}

/// How the engine starts each account's lines.
pub fn log_label(k: &str) -> &'static str {
    match k {
        "onedrive_business" => "OneDrive İş",
        "icloud" => "iCloud",
        _ => "OneDrive",
    }
}

pub fn acct_icon(k: &str) -> icons::Icon {
    match k {
        "onedrive_business" => icons::BRIEFCASE,
        "icloud" => icons::APPLE,
        _ => icons::CLOUD,
    }
}

pub fn fmt_bytes(lang: &str, n: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n, 0);
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if i == 0 || (v * 10.0).round() % 10.0 == 0.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {}", if lang == "en" { s } else { s.replace('.', ",") }, units[i])
}

pub fn fmt_speed(lang: &str, n: u64) -> String {
    fmt_bytes(lang, n as f64) + &t(lang, "/sn")
}

/// Beta builds are 0.2.0-beta.<yyyyMMddHHmm>; shown as "0.2b · 20.12.2026 15:30".
pub fn fmt_version(v: &str) -> String {
    let Some((base, d)) = v.split_once("-beta.").filter(|(_, d)| d.len() == 12 && d.is_ascii()) else { return v.into() };
    let short = base.rsplit_once('.').map_or(base, |b| b.0);
    format!("{short}b · {}.{}.{} {}:{}", &d[6..8], &d[4..6], &d[..4], &d[8..10], &d[10..])
}

/// "13 dakika", "2 sa 5 dk", "1 gün 3 sa"
fn span(lang: &str, secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    let n = |key: &str, v: u64| tv(lang, key, &[("n", &v.to_string())]);
    match (m / 1440, m % 1440 / 60, m % 60) {
        (0, 0, 0) => t(lang, "1 dk'dan az"),
        (0, 0, mm) => n("{n} dakika", mm),
        (0, h, 0) => n("{n} sa", h),
        (0, h, mm) => format!("{} {}", n("{n} sa", h), n("{n} dk", mm)),
        (d, 0, _) => n("{n} gün", d),
        (d, h, _) => format!("{} {}", n("{n} gün", d), n("{n} sa", h)),
    }
}

/// What the top of the panel says.
struct Summary {
    part: f32,
    icon: Option<icons::Icon>,
    title: String,
    sub: String,
}

impl App {
    pub fn new(ctx: &egui::Context, b: Box<dyn Backend>, rx: Receiver<Event>, version: &str) -> Self {
        egui_extras::install_image_loaders(ctx);
        install_fonts(ctx);
        let cfg = b.config();
        let mut app = Self {
            rx,
            version: version.into(),
            p: BLACK,
            page: Page::Home,
            overlay: None,
            wide: false,
            max: false,
            tick: Tick::default(),
            tick_at: Instant::now(),
            samples: HashMap::new(),
            graph_max: 16.0 * 1024.0,
            log: b.log(),
            quota: HashMap::new(),
            items: HashMap::new(),
            expanded: HashSet::new(),
            picked: BTreeSet::new(),
            anchor: None,
            manual: HashSet::new(),
            paint: None,
            pick: None,
            wiz: Wizard::default(),
            sign: SignIn::default(),
            asks: b.ask_delete(),
            update: None,
            updating: false,
            toast: None,
            cfg,
            b,
        };
        app.apply_theme(ctx);
        app.load_quota();
        if !app.cfg.setup_done {
            app.open_wizard(0, None);
        }
        app
    }

    pub fn t(&self, s: &str) -> String {
        t(&self.cfg.lang, s)
    }

    pub fn tv(&self, s: &str, vars: &[(&str, &str)]) -> String {
        tv(&self.cfg.lang, s, vars)
    }

    pub fn name(&self, k: &str) -> String {
        acct_name(&self.cfg.lang, k)
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let dark = self.cfg.theme != "light";
        self.p = if dark { BLACK } else { LIGHT };
        apply_style(ctx, &self.p, dark);
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    /// Stores changed settings; on an error the page goes back to what is stored.
    pub fn save(&mut self, ctx: &egui::Context, cfg: Config) {
        let theme = cfg.theme != self.cfg.theme;
        match self.b.save_config(cfg.clone()) {
            Ok(()) => self.cfg = cfg,
            Err(e) => {
                self.toast(e);
                self.cfg = self.b.config();
            }
        }
        if theme {
            self.apply_theme(ctx);
        }
    }

    pub fn load_quota(&mut self) {
        for k in ACCOUNTS {
            if self.cfg.account(k).connected {
                self.b.start(Request::Quota(k));
            } else {
                self.quota.remove(k);
            }
        }
    }

    pub fn load_items(&mut self, k: &'static str, path: &str) {
        self.items.insert((k, path.into()), None);
        self.b.start(Request::Items(k, path.into()));
    }

    pub fn forget_items(&mut self, k: &str) {
        self.items.retain(|(a, _), _| *a != k);
        self.expanded.retain(|(a, _)| *a != k);
        self.picked.retain(|(a, _)| *a != k);
    }

    pub fn open_ask(&mut self) {
        self.asks = self.b.ask_delete();
        self.asks.retain(|_, l| !l.is_empty());
        if self.asks.is_empty() {
            self.overlay = self.overlay.filter(|o| !matches!(o, Overlay::Ask(_)));
        } else if self.overlay.is_none() || matches!(self.overlay, Some(Overlay::Ask(_))) {
            self.overlay = Some(Overlay::Ask(false));
        }
    }

    /// Takes in what the app sent. Also runs while the window is hidden.
    pub fn logic(&mut self, ctx: &egui::Context) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Tick(tick) => {
                    let all = tick.accounts.iter().map(|(k, v)| (*k, *v)).chain([("", (tick.up, tick.down))]);
                    for (k, v) in all {
                        let list = self.samples.entry(k).or_default();
                        list.push_back(v);
                        if list.len() > SAMPLES {
                            list.pop_front();
                        }
                    }
                    self.tick = tick;
                    self.tick_at = Instant::now();
                    if ctx.input(|i| i.viewport().visible()) != Some(false) {
                        self.log = self.b.log();
                    }
                }
                Event::Show => {
                    self.log = self.b.log();
                    self.load_quota();
                    if !self.wide {
                        self.place(ctx);
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Event::AskDelete => self.open_ask(),
                Event::ConfigChanged => self.cfg = self.b.config(),
                Event::Folder(path) => {
                    let (Some(path), Some(pick)) = (path, self.pick.take()) else { continue };
                    match pick {
                        Pick::Root => {
                            self.wiz.root = path;
                            if !self.wiz.touched {
                                self.wiz.local = self.default_local(self.wiz.acct);
                            }
                        }
                        Pick::WizardLocal => (self.wiz.local, self.wiz.touched) = (path, true),
                        Pick::Local(k) => {
                            let mut cfg = self.cfg.clone();
                            cfg.account_mut(k).local = path;
                            self.save(ctx, cfg);
                        }
                    }
                }
                Event::SigninUrl(url) => self.sign.url = Some(url),
                Event::AppleNeedsCode => {
                    self.sign.busy = None;
                    self.sign.needs_code = true;
                }
                Event::SignedIn(k, Ok(())) => {
                    self.sign = SignIn::default();
                    self.cfg = self.b.config();
                    self.forget_items(k);
                    self.load_quota();
                    self.toast(self.t("Oturum açıldı ✓"));
                    if self.overlay == Some(Overlay::SignIn(k)) {
                        self.overlay = None;
                    }
                }
                Event::SignedIn(_, Err(e)) => {
                    self.sign.busy = None;
                    self.sign.err = e;
                }
                Event::Items(k, path, r) => {
                    self.items.insert((k, path), Some(r));
                }
                Event::Quota(k, Some(q)) => {
                    self.quota.insert(k, q);
                }
                Event::Quota(k, None) => {
                    self.quota.remove(k);
                }
                Event::UpdateFound(v) => self.update = Some(v),
                Event::UpdateChecked(r) => {
                    self.updating = false;
                    match r {
                        Ok(Some(v)) => self.update = Some(v),
                        Ok(None) => self.toast(self.t("CloudTide güncel")),
                        Err(e) => self.toast(self.tv("Güncelleme denetlenemedi: {e}", &[("e", &e)])),
                    }
                }
                Event::InstallFailed(e) => {
                    self.updating = false;
                    self.toast(self.tv("Güncelleme kurulamadı: {e}", &[("e", &e)]));
                }
            }
        }
    }

    pub fn default_local(&self, k: &str) -> String {
        // The folder's name stays the same in every language.
        format!("{}\\{}", self.wiz.root, acct_name("tr", k))
    }

    /// Small: above the tray, in the corner of the screen. Wide: in the middle.
    fn place(&self, ctx: &egui::Context) {
        let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        let Some([x, y, w, h]) = self.b.work_area().map(|a| a.map(|v| v / ppp)) else { return };
        let gap = 12.0;
        let want = if self.wide { WIDE } else { PANEL };
        let size = vec2(want.x.min(w - 2.0 * gap), want.y.min(h - 2.0 * gap));
        let at = if self.wide { pos2(x + (w - size.x) / 2.0, y + (h - size.y) / 2.0) } else { pos2(x + w - size.x - gap, y + h - size.y - gap) };
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(if self.wide { 820.0 } else { size.x }, 480.0_f32.min(size.y))));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(at));
    }

    pub fn set_wide(&mut self, ctx: &egui::Context, wide: bool) {
        if self.max {
            self.max = false;
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        self.wide = wide;
        self.place(ctx);
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Closing hides to the tray; "Çıkış" in the tray menu quits.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, self.p.bg);
        let area = |ui: &mut Ui, rect: Rect, id: &str, f: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(id).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                f(ui);
            });
        };
        let col = if self.wide { full.with_max_x(full.left() + PANEL.x) } else { full };
        let head = full.with_max_y(full.top() + HEAD);
        let nav = col.with_min_y(col.bottom() - NAV);
        self.head(ui, head);
        let body = Rect::from_min_max(pos2(col.left(), head.bottom()), pos2(col.right(), nav.top()));
        if self.wide {
            let right = Rect::from_min_max(pos2(col.right() + 1.0, head.bottom()), full.max);
            ui.painter().vline(col.right(), head.bottom()..=full.bottom(), (1.0, self.p.line));
            area(ui, body, "home", &mut |ui| self.home(ui));
            area(ui, nav, "nav", &mut |ui| self.nav(ui));
            area(ui, right, "page", &mut |ui| self.page(ui));
        } else if self.overlay.is_some() {
            area(ui, body.with_max_y(full.bottom()), "page", &mut |ui| self.page(ui));
        } else {
            area(ui, body, "page", &mut |ui| if self.page == Page::Home { self.home(ui) } else { self.page(ui) });
            area(ui, nav, "nav", &mut |ui| self.nav(ui));
        }
        self.show_toast(ui, full);
        ui.painter().rect_stroke(full, if self.wide { 0.0 } else { 8.0 }, (1.0, self.p.line), egui::StrokeKind::Inside);
        if self.wide && !self.max {
            resize_edges(ui, full);
        }
    }

    fn head(&mut self, ui: &mut Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        let r = ui.interact(rect, ui.scope_id().with("drag"), Sense::click_and_drag());
        if r.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut toggle_max = self.wide && r.double_clicked();
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 6.0))).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, icons::CLOSE, &self.t("Tepsiye gizle")) {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if self.wide {
                toggle_max |= icon_button(ui, if self.max { icons::RESTORE } else { icons::MAXIMIZE }, &self.t(if self.max { "Önceki boyut" } else { "Ekranı kapla" }));
                if icon_button(ui, icons::MINIMIZE, &self.t("Simge durumuna küçült")) {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
            }
            let tip = if self.wide { "Küçük panel" } else { "Geniş pencere" };
            if icon_button(ui, if self.wide { icons::SHRINK } else { icons::OPEN }, &self.t(tip)) {
                self.set_wide(&ctx, !self.wide);
            }
        });
        if toggle_max {
            self.max = !self.max;
            ctx.send_viewport_cmd(ViewportCommand::Maximized(self.max));
        }
        let mut x = rect.left() + 18.0;
        if !self.wide && self.page != Page::Home && self.overlay.is_none() {
            ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(34.0, 34.0))), |ui| {
                if icon_button(ui, icons::CHEV_L, &self.t("Geri")) {
                    self.page = Page::Home;
                }
            });
            x += 28.0;
        }
        logo(ui, Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(24.0, 24.0)));
        ui.painter().text(pos2(x + 33.0, rect.center().y), egui::Align2::LEFT_CENTER, "CloudTide", egui::FontId::new(15.0, bold()), self.p.text);
    }

    fn nav(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, self.p.raised);
        ui.painter().hline(rect.x_range(), rect.top(), (1.0, self.p.line));
        let w = rect.width() / 4.0;
        let p = self.p;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let running = self.tick.state == State::Running;
            let (icon, text) = if running { (icons::PAUSE, "Duraklat") } else { (icons::PLAY, "Sürdür") };
            if nav_button(ui, &p, icon, &self.t(text), w, false) {
                if running { self.b.pause() } else { self.b.resume() }
                self.tick.state = if running { State::Paused } else { State::Running };
            }
            if nav_button(ui, &p, icons::SYNC, &self.t("Şimdi eşitle"), w, false) {
                self.b.sync_now();
                self.toast(self.t("Eşitleme başlatıldı"));
            }
            let on = matches!(self.page, Page::Account(_, Tab::Folders));
            if nav_button(ui, &p, icons::FOLDER, &self.t("Klasörler"), w, on) {
                match ACCOUNTS.into_iter().find(|k| self.cfg.account(k).connected) {
                    Some(k) => self.page = Page::Account(k, Tab::Folders),
                    None => self.open_wizard(1, None),
                }
            }
            if nav_button(ui, &p, icons::GEAR, &self.t("Ayarlar"), w, self.page == Page::Settings) {
                self.page = Page::Settings;
            }
        });
    }

    fn show_toast(&mut self, ui: &Ui, full: Rect) {
        let Some((text, at)) = &self.toast else { return };
        if at.elapsed().as_secs() >= 7 {
            self.toast = None;
            return;
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast"));
        let painter = ui.ctx().layer_painter(layer);
        let galley = painter.layout(text.clone(), egui::FontId::proportional(13.0), self.p.bg, (full.width() - 60.0).min(480.0));
        let size = galley.size() + vec2(24.0, 16.0);
        let rect = Rect::from_center_size(pos2(full.center().x, full.bottom() - NAV - 14.0 - size.y / 2.0), size);
        painter.rect_filled(rect, 8.0, self.p.text);
        painter.galley(rect.min + vec2(12.0, 8.0), galley, self.p.bg);
        ui.ctx().request_repaint_after_secs(1.0);
    }

    // ---------- home ----------

    /// Next hour (from now) when syncing is allowed again.
    fn next_allowed(&self) -> String {
        let now = chrono::Local::now();
        (1..=168)
            .map(|i| now + chrono::Duration::hours(i))
            .find(|n| allowed(&self.cfg.schedule, n.weekday().num_days_from_monday() as usize, n.hour()))
            .map(|n| format!("{} {:02}:00", i18n::day_names(&self.cfg.lang)[n.weekday().num_days_from_monday() as usize], n.hour()))
            .unwrap_or_else(|| self.t("hiç (tablo boş)"))
    }

    fn summary(&self) -> Summary {
        let lang = &self.cfg.lang;
        let p = self.tick.progress.values().fold(Progress::default(), |a, p| Progress {
            files: a.files + p.files,
            bytes: a.bytes + p.bytes,
            done_files: a.done_files + p.done_files,
            done_bytes: a.done_bytes + p.done_bytes,
        });
        let moving = p.files > p.done_files;
        let part = match moving {
            true if p.bytes > 0 => p.done_bytes as f32 / p.bytes as f32,
            true => p.done_files as f32 / p.files as f32,
            false => 0.0,
        };
        let left = p.bytes.saturating_sub(p.done_bytes);
        let files = self.tv("{n} dosya, {b}", &[("n", &p.files.saturating_sub(p.done_files).to_string()), ("b", &fmt_bytes(lang, left as f64))]);
        match self.tick.state {
            State::Paused => {
                let sub = if moving { files } else { self.t("Hiçbir hesapta veri gönderilmiyor veya alınmıyor.") };
                Summary { part, icon: Some(icons::PAUSE), title: self.t("Duraklatıldı"), sub }
            }
            State::Schedule => Summary {
                part,
                icon: Some(icons::CLOCK),
                title: self.t("Eşitleme saatleri dışında"),
                sub: self.tv("Bu saat eşitleme tablosunda kapalı. Sonraki başlangıç: {t}.", &[("t", &self.next_allowed())]),
            },
            State::Running if moving => {
                // The last 30 s smooth out the gaps between files; finished files only, so it errs a little late.
                let recent: Vec<_> = self.samples.get("").into_iter().flatten().rev().take(30).collect();
                let speed = recent.iter().map(|s| s.0 + s.1).sum::<u64>() as f64 / recent.len().max(1) as f64;
                if speed < 1024.0 {
                    return Summary { part, icon: None, title: self.t("Süre hesaplanıyor…"), sub: files };
                }
                let secs = (left as f64 / speed).min(9e7); // three years: more says nothing
                let (now, end) = (chrono::Local::now(), chrono::Local::now() + chrono::Duration::seconds(secs as i64));
                let at = end.format(if end.date_naive() == now.date_naive() { "%H:%M" } else { "%d.%m. %H:%M" }).to_string();
                Summary {
                    part,
                    icon: None,
                    title: self.tv("{span} kaldı", &[("span", &span(lang, secs))]),
                    sub: format!("{files}\n{}", self.tv("Yaklaşık {t} biter.", &[("t", &at)])),
                }
            }
            State::Running => match self.tick.working.values().next() {
                Some(w) => Summary { part: 0.0, icon: Some(icons::SYNC), title: self.t("Eşitleniyor"), sub: te(lang, w) },
                None if !ACCOUNTS.iter().any(|k| self.cfg.account(k).connected) => {
                    Summary { part: 0.0, icon: Some(icons::CLOUD), title: self.t("Bağlı değil"), sub: self.t("Eşitlenecek hesap yok. Başlamak için bir hesap bağlayın.") }
                }
                None => Summary { part: 1.0, icon: Some(icons::DONE), title: self.t("Eşitlendi"), sub: self.t("Her şey eşitlendi. Değişiklikler aralıklarla denetleniyor.") },
            },
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.hero(ui);
            if let Some(v) = self.update.clone() {
                let text = self.tv("Yeni sürüm {v} · Güncelle", &[("v", &fmt_version(&v))]);
                if self.notice(ui, icons::DOWNLOAD, &text) {
                    self.install_update();
                }
            }
            let n: usize = self.asks.values().map(Vec::len).sum();
            if n > 0 && self.notice(ui, icons::TRASH, &self.tv("{n} silinen dosya onay bekliyor", &[("n", &n.to_string())])) {
                self.open_ask();
            }
            let mut rows = ACCOUNTS;
            rows.sort_by_key(|k| !self.cfg.account(k).connected); // the unconnected ones last
            for k in rows {
                self.account_row(ui, k);
            }
            line(ui, &self.p);
            self.recent(ui);
        });
    }

    pub fn install_update(&mut self) {
        if !self.updating {
            self.updating = true;
            self.toast(self.t("Güncelleme indiriliyor…"));
            self.b.start(Request::InstallUpdate);
        }
    }

    fn hero(&mut self, ui: &mut Ui) {
        let (s, p, lang) = (self.summary(), self.p, self.cfg.lang.clone());
        let white = egui::Color32::WHITE;
        let bg = ui.painter().add(egui::Shape::Noop);
        let r = egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 22)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                let (rect, r) = ui.allocate_exact_size(vec2(118.0, 118.0), Sense::hover());
                let pct = format!("{:.0}", (s.part * 100.0).floor());
                r.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, self.tv("Yüzde {n} tamamlandı", &[("n", &pct)])));
                let part = ui.ctx().animate_value_with_time(ui.scope_id().with("ring"), s.part, 0.4);
                ring(ui, rect, part, p.hero_track, p.hero_accent);
                match s.icon {
                    Some(i) => paint_icon(ui, i, 38.0, rect.center(), white),
                    None => {
                        let text = if lang == "tr" { format!("%{pct}") } else { format!("{pct}%") };
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::new(25.0, bold()), white);
                    }
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    title(ui, s.title, 21.0, white);
                    text(ui, s.sub, 13.0, white);
                    if self.tick.state == State::Running {
                        ui.add_space(4.0);
                        text(ui, format!("↓ {}", fmt_speed(&lang, self.tick.down)), 13.0, p.hero_accent);
                        text(ui, format!("↑ {}", fmt_speed(&lang, self.tick.up)), 13.0, p.hero_accent);
                    }
                });
            });
        });
        ui.painter().set(bg, egui::Shape::rect_filled(r.response.rect, 0.0, p.hero));
    }

    /// A full-width strip that does something when clicked.
    fn notice(&self, ui: &mut Ui, icon: icons::Icon, s: &str) -> bool {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, s));
        let focus = r.hovered() || r.has_focus();
        ui.painter().rect_filled(rect, 0.0, if focus { self.p.text } else { self.p.accent });
        paint_icon(ui, icon, 17.0, pos2(rect.left() + 28.0, rect.center().y), self.p.bg);
        ui.painter().text(pos2(rect.left() + 48.0, rect.center().y), egui::Align2::LEFT_CENTER, s, egui::FontId::new(13.0, bold()), self.p.bg);
        r.clicked()
    }

    fn account_row(&mut self, ui: &mut Ui, k: &'static str) {
        let (p, lang) = (self.p, self.cfg.lang.clone());
        let on = self.cfg.account(k).connected;
        line(ui, &p);
        let bg = ui.painter().add(egui::Shape::Noop);
        let mut connect = false;
        let name = self.name(k);
        let row = ui.scope_builder(UiBuilder::new().id_salt(k).sense(if on { Sense::click() } else { Sense::hover() }), |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 13)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add(img(acct_icon(k), 22.0, p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !on {
                            connect = button(ui, None, t(&lang, "Bağla"), true);
                        } else if let Some((up, down)) = self.tick.accounts.get(k).filter(|s| s.0 + s.1 > 0) {
                            ui.allocate_ui_with_layout(vec2(96.0, 34.0), Layout::top_down(Align::Max), |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                text(ui, format!("↓ {}", fmt_speed(&lang, *down)), 12.0, p.muted);
                                text(ui, format!("↑ {}", fmt_speed(&lang, *up)), 12.0, p.muted);
                            });
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            title(ui, &name, 15.0, p.text);
                            let (state, color) = match self.tick.state {
                                _ if !on => ("Bağlı değil", p.muted),
                                State::Paused => ("Duraklatıldı", p.muted),
                                State::Schedule => ("Eşitleme saatleri dışında", p.muted),
                                _ if self.tick.working.contains_key(k) => ("Eşitleniyor", p.accent),
                                _ => ("Eşitlendi", p.muted),
                            };
                            text(ui, t(&lang, state), 13.0, color);
                        });
                    });
                });
                if let Some((used, total)) = self.quota.get(k).filter(|_| on) {
                    bar(ui, &p, (*used as f64 / (*total).max(1) as f64) as f32);
                    text(ui, format!("{} / {}", fmt_bytes(&lang, *used as f64), fmt_bytes(&lang, *total as f64)), 12.0, p.muted);
                }
            });
        });
        let r = row.response;
        if on {
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            let here = self.wide && matches!(self.page, Page::Account(a, _) if a == k);
            if r.hovered() || r.has_focus() || here {
                ui.painter().set(bg, egui::Shape::rect_filled(r.rect, 0.0, if r.hovered() || r.has_focus() { p.hover } else { p.raised }));
            }
            if r.clicked() {
                self.page = Page::Account(k, Tab::General);
            }
        }
        if connect {
            // An account never set up goes through the wizard, so it gets a folder.
            if self.cfg.account(k).local.is_empty() { self.open_wizard(2, Some(k)) } else { self.open_sign_in(k) }
        }
    }

    fn recent(&mut self, ui: &mut Ui) {
        let (p, lang) = (self.p, self.cfg.lang.clone());
        egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                title(ui, t(&lang, "Son dosyalar"), 14.0, p.text);
                if !self.wide || self.page != Page::Home {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(egui::RichText::new(t(&lang, "Tümünü gör")).size(12.0).color(p.accent)).frame(false)).clicked() {
                            self.page = if self.wide { Page::Home } else { Page::Activity };
                        }
                    });
                }
            });
            let mut n = 0;
            for l in &self.log {
                let (_, s) = split_label(&l.text);
                let Some((what, path)) = ["İndirildi", "Gönderildi"].iter().find_map(|w| Some((*w, s.strip_prefix(w)?.strip_prefix(": ")?))) else { continue };
                n += 1;
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        text(ui, format!("{}, {}", t(&lang, what), l.time.get(11..16).unwrap_or_default()), 12.0, p.muted);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let file = path.rsplit('/').next().unwrap_or(path);
                            ui.add(egui::Label::new(egui::RichText::new(file).color(p.text)).truncate()).on_hover_text(path);
                        });
                    });
                });
                if n >= 4 && ui.cursor().top() > ui.clip_rect().bottom() - 26.0 {
                    break;
                }
            }
            if n == 0 {
                text(ui, t(&lang, "Henüz bir şey yok."), 13.0, p.muted);
            }
        });
    }

    /// Opens one page, for the preview example.
    #[doc(hidden)]
    pub fn preview(&mut self, page: &str, wide: bool) {
        self.wide = wide;
        match page {
            "activity" => self.page = Page::Activity,
            "folders" => {
                self.page = Page::Account("onedrive", Tab::Folders);
                for p in ["", "Fotoğraflar"] {
                    self.expanded.insert(("onedrive", p.into()));
                    self.load_items("onedrive", p);
                }
                self.picked.insert(("onedrive", "Sunum.pptx".into()));
            }
            "account" => self.page = Page::Account("onedrive", Tab::Settings),
            "settings" => self.page = Page::Settings,
            "support" => self.overlay = Some(Overlay::Support),
            "ask" => self.open_ask(),
            "add" => self.open_wizard(1, None),
            "apple" => {
                self.open_wizard(2, Some("icloud"));
                self.cfg.icloud.connected = false;
            }
            "update" => (self.update, self.toast) = (Some("0.3.0".into()), Some((self.t("Eşitleme başlatıldı"), Instant::now()))),
            _ => {}
        }
    }

    /// How far into the current second, for the graph.
    pub fn second(&self) -> f32 {
        self.tick_at.elapsed().as_secs_f32().min(1.0)
    }
}

/// The window has no frame of its own: its edges resize it.
fn resize_edges(ui: &Ui, full: Rect) {
    use egui::viewport::ResizeDirection as D;
    let Some(at): Option<Pos2> = ui.input(|i| i.pointer.hover_pos()) else { return };
    let e = 5.0;
    let (l, r, t, b) = (at.x < full.left() + e, at.x > full.right() - e, at.y < full.top() + e, at.y > full.bottom() - e);
    let (dir, cursor) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, egui::CursorIcon::ResizeNwSe),
        (_, true, _, true) => (D::SouthEast, egui::CursorIcon::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, egui::CursorIcon::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, egui::CursorIcon::ResizeNeSw),
        (true, ..) => (D::West, egui::CursorIcon::ResizeHorizontal),
        (_, true, ..) => (D::East, egui::CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (D::North, egui::CursorIcon::ResizeVertical),
        (.., true) => (D::South, egui::CursorIcon::ResizeVertical),
        _ => return,
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(fmt_bytes("tr", 3_670_016.0), "3,5 MB");
        assert_eq!(fmt_bytes("en", 1024.0), "1 KB");
        assert_eq!(fmt_version("0.2.0-beta.202612312130"), "0.2b · 31.12.2026 21:30");
        assert_eq!(fmt_version("0.2.0"), "0.2.0");
        assert_eq!(span("tr", 780.0), "13 dakika");
        assert_eq!(span("tr", 7500.0), "2 sa 5 dk");
        assert_eq!(span("en", 5.0), "under 1 min");
    }
}
