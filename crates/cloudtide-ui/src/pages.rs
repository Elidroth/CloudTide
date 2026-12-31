//! Everything besides the home column: activity, account pages, settings,
//! the setup wizard and the questions.
use crate::app::*;
use crate::i18n::{day_names, split_label, te};
use crate::widgets::*;
use crate::{icons, *};
use chrono::{Datelike, Timelike};
use std::time::Instant;
use egui::{Align, ComboBox, Frame, Label, Layout, Margin, Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, UiBuilder, pos2, vec2};

fn parent(p: &str) -> Option<&str> {
    p.rsplit_once('/').map(|(up, _)| up)
}

/// A setting covers the folder and everything below it unless a subfolder
/// has its own; the sync engine reads the rules the same way.
fn mode_of(modes: &BTreeMap<String, Mode>, p: &str) -> Mode {
    let mut at = Some(p);
    while let Some(q) = at {
        if let Some(m) = modes.get(q) {
            return *m;
        }
        at = parent(q);
    }
    Mode::Off
}

/// `files` are the root's files; a setting on one of the `picked` ones goes to all of them.
fn set_mode(modes: &mut BTreeMap<String, Mode>, p: &str, v: Mode, files: &[&str], picked: &[&str]) {
    let root = modes.get("").copied().unwrap_or(Mode::Off);
    if p.is_empty() {
        // The "all root files" setting clears each file's own one.
        for f in files {
            modes.remove(*f);
        }
        modes.insert(String::new(), v);
    } else if files.contains(&p) {
        for f in if picked.contains(&p) { picked } else { std::slice::from_ref(&p) } {
            if root == v {
                modes.remove(*f);
            } else {
                modes.insert(f.to_string(), v);
            }
        }
    } else {
        // Subfolders follow the new setting; one that matches its parent needs no rule.
        let below = format!("{p}/");
        modes.retain(|q, _| !q.starts_with(&below));
        if parent(p).is_some_and(|up| mode_of(modes, up) == v) {
            modes.remove(p);
        } else {
            modes.insert(p.into(), v);
        }
    }
}

const PRESET_MB: [u64; 10] = [1, 2, 4, 6, 8, 10, 15, 20, 30, 50];
const PRESET_KB: [u64; 10] = [50, 100, 150, 200, 300, 400, 500, 600, 800, 900];

fn hours(from: u32, to: u32) -> u32 {
    (0..24).filter(|h| if from < to { (from..to).contains(h) } else { *h >= from || *h < to }).fold(0, |m, h| m | 1 << h)
}

fn schedules() -> [(&'static str, Vec<u32>); 4] {
    let week = |work: u32, weekend: u32| vec![work, work, work, work, work, weekend, weekend];
    [
        ("Her zaman", vec![ALL_DAY; 7]),
        ("Geceleri (22–07)", vec![hours(22, 7); 7]),
        ("Mesai dışında", week(hours(18, 8), ALL_DAY)),
        ("Yalnızca hafta sonu", week(0, ALL_DAY)),
    ]
}

impl App {
    pub fn page(&mut self, ui: &mut Ui) {
        let id = match (self.overlay, self.page) {
            (Some(Overlay::Wizard), _) => format!("wizard{}", self.wiz.step),
            (Some(o), _) => format!("overlay{}", matches!(o, Overlay::Ask(true))),
            (_, Page::Account(k, tab)) => format!("{k}{}", tab as u8),
            (_, p) => format!("page{}", p == Page::Settings),
        };
        ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin { left: 18, right: 18, top: 10, bottom: 18 }).show(ui, |ui| {
                ui.set_width(ui.available_width().min(720.0));
                match self.overlay {
                    Some(Overlay::Wizard) => self.wizard(ui),
                    Some(Overlay::SignIn(k)) => self.sign_in_page(ui, k),
                    Some(Overlay::SignOut(k)) => self.sign_out_page(ui, k),
                    Some(Overlay::Support) => self.support(ui),
                    Some(Overlay::Ask(second)) => self.ask(ui, second),
                    None => match self.page {
                        Page::Home | Page::Activity => {
                            title(ui, self.t("Etkinlik"), 19.0, self.p.text);
                            self.activity(ui, "");
                        }
                        Page::Account(k, tab) => self.account_page(ui, k, tab),
                        Page::Settings => self.settings(ui),
                    },
                }
            });
        });
    }

    fn section(&self, ui: &mut Ui, icon: icons::Icon, s: &str) {
        ui.add_space(14.0);
        line(ui, &self.p);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(img(icon, 17.0, self.p.accent));
            title(ui, self.t(s), 15.0, self.p.text);
        });
    }

    /// A setting: what it is on the left, its control (`w` wide) on the right.
    fn row(&self, ui: &mut Ui, name: &str, what: &str, w: f32, ctrl: impl FnOnce(&mut Ui)) {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            let left = ui.available_width() - w - 12.0;
            ui.vertical(|ui| {
                ui.set_width(left);
                ui.spacing_mut().item_spacing.y = 2.0;
                title(ui, name, 13.0, self.p.text);
                if !what.is_empty() {
                    text(ui, what, 12.0, self.p.muted);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Min), ctrl);
        });
    }

    // ---------- activity ----------

    /// Speed graph and log of one account, or of all ("").
    fn activity(&mut self, ui: &mut Ui, k: &'static str) {
        let (p, lang) = (self.p, self.cfg.lang.clone());
        if let Some(w) = self.tick.working.get(k).filter(|_| self.tick.state == State::Running) {
            text(ui, te(&lang, split_label(w).1), 13.0, p.accent);
        }
        ui.add_space(4.0);
        let (up, down) = self.samples.get(k).and_then(|s| s.back()).copied().unwrap_or_default();
        let limit = |v: u64| if v > 0 { fmt_speed(&lang, v * 1024) } else { self.t("sınırsız") };
        let limits = if k.is_empty() {
            self.tv("Sınır: ↑ {up} · ↓ {down}", &[("up", &limit(self.cfg.up_kbps)), ("down", &limit(self.cfg.down_kbps))])
        } else {
            let a = self.cfg.account(k);
            self.tv("Bu hesap: ↑ {up} · ↓ {down}", &[("up", &limit(a.up_kbps)), ("down", &limit(a.down_kbps))])
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            text(ui, format!("↓ {} {}", self.t("Alma"), fmt_speed(&lang, down)), 13.0, p.text);
            text(ui, format!("↑ {} {}", self.t("Gönderme"), fmt_speed(&lang, up)), 13.0, p.accent);
        });
        self.graph(ui, k);
        text(ui, limits, 12.0, p.muted);
        self.section(ui, icons::ACTIVITY, "Etkinlik");
        let mut any = false;
        for l in &self.log {
            let (label, s) = split_label(&l.text);
            if !k.is_empty() && label != Some(log_label(k)) {
                continue;
            }
            any = true;
            let s = te(&lang, if k.is_empty() { &l.text } else { s });
            ui.horizontal_top(|ui| {
                ui.add_sized([112.0, 16.0], Label::new(RichText::new(&l.time).size(12.0).color(p.muted)));
                text(ui, s, 13.0, p.text);
            });
        }
        if !any {
            text(ui, self.t("Henüz bir şey yok."), 13.0, p.muted);
        }
    }

    fn graph(&mut self, ui: &mut Ui, k: &'static str) {
        let (p, lang) = (self.p, self.cfg.lang.clone());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
        let empty = Default::default();
        let samples = self.samples.get(k).unwrap_or(&empty);
        let top = samples.iter().map(|s| s.0.max(s.1)).max().unwrap_or(0).max(16 * 1024) as f32 * 1.15;
        self.graph_max = top.max(self.graph_max + (top - self.graph_max) * 0.15); // grows at once, shrinks gently
        let max = self.graph_max;
        let font = egui::FontId::proportional(11.0);
        let plot = Rect::from_min_max(rect.min + vec2(66.0, 6.0), rect.max - vec2(0.0, 18.0));
        for i in 0..=4 {
            let y = egui::lerp(plot.y_range(), i as f32 / 4.0);
            ui.painter().hline(plot.x_range(), y, (1.0, p.line));
            ui.painter().text(pos2(rect.left(), y), egui::Align2::LEFT_CENTER, fmt_speed(&lang, (max * (4 - i) as f32 / 4.0) as u64), font.clone(), p.muted);
        }
        ui.painter().text(plot.left_bottom() + vec2(0.0, 3.0), egui::Align2::LEFT_TOP, self.t("2 dk önce"), font.clone(), p.muted);
        ui.painter().text(plot.right_bottom() + vec2(0.0, 3.0), egui::Align2::RIGHT_TOP, self.t("şimdi"), font, p.muted);
        if samples.is_empty() {
            return;
        }
        let step = plot.width() / (SAMPLES - 1) as f32;
        let frac = self.second();
        let painter = ui.painter().with_clip_rect(plot.expand2(vec2(0.0, 2.0)));
        for (up, color) in [(false, p.text), (true, p.accent)] {
            let y = |s: &(u64, u64)| plot.bottom() - plot.height() * (if up { s.0 } else { s.1 }) as f32 / max;
            let mut points: Vec<_> = samples.iter().enumerate().map(|(i, s)| pos2(plot.right() - ((samples.len() - 1 - i) as f32 + frac) * step, y(s))).collect();
            points.push(pos2(plot.right(), points[points.len() - 1].y)); // the newest value runs to the right edge
            painter.add(Shape::line(points, Stroke::new(2.0, color)));
        }
        // One sample a second; the lines slide between them.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    // ---------- account ----------

    fn account_page(&mut self, ui: &mut Ui, k: &'static str, tab: Tab) {
        let p = self.p;
        let linked: Vec<_> = ACCOUNTS.into_iter().filter(|a| self.cfg.account(a).connected).collect();
        if !linked.contains(&k) {
            self.page = Page::Home;
            return;
        }
        if linked.len() > 1 && !self.wide {
            let items: Vec<_> = linked.iter().map(|a| (*a, self.name(a))).collect();
            if let Some(a) = segments(ui, &p, k, &items) {
                self.page = Page::Account(a, tab);
            }
            ui.add_space(6.0);
        }
        title(ui, self.name(k), 19.0, p.text);
        text(ui, &self.cfg.account(k).local, 12.0, p.muted);
        ui.add_space(4.0);
        let tabs = [(Tab::General, "Genel"), (Tab::Folders, "Klasörler"), (Tab::Settings, "Ayarlar")].map(|(v, s)| (v, self.t(s)));
        if let Some(t) = segments(ui, &p, tab, &tabs) {
            self.page = Page::Account(k, t);
        }
        ui.add_space(4.0);
        match tab {
            Tab::General => self.activity(ui, k),
            Tab::Folders => {
                self.folders(ui, k, false);
                ui.add_space(6.0);
                text(ui, self.t("Online: dosyalar Gezgin'de görünür ama yer kaplamaz, açınca iner (CloudTide tepside açık olmalı). Lokal: her şey bu bilgisayarda da durur."), 12.0, p.muted);
            }
            Tab::Settings => self.account_settings(ui, k),
        }
    }

    fn account_settings(&mut self, ui: &mut Ui, k: &'static str) {
        let p = self.p;
        self.section(ui, icons::CLOUD, "Depolama");
        match self.quota.get(k) {
            Some((used, total)) => {
                let lang = &self.cfg.lang;
                bar(ui, &p, (*used as f64 / (*total).max(1) as f64) as f32);
                let vars = [("used", &*fmt_bytes(lang, *used as f64)), ("total", &*fmt_bytes(lang, *total as f64))];
                text(ui, self.tv("{used} / {total} kullanılıyor", &vars), 12.0, p.muted);
            }
            None => _ = text(ui, self.t("Yükleniyor…"), 12.0, p.muted),
        }
        self.section(ui, icons::FOLDER, "Bu bilgisayardaki klasör");
        let local = self.cfg.account(k).local.clone();
        text(ui, &local, 13.0, p.text);
        text(ui, self.t("Klasörü değiştirirseniz sonraki eşitleme yeni klasörü doldurur. Eski klasör olduğu gibi kalır."), 12.0, p.muted);
        ui.horizontal(|ui| {
            if button(ui, Some(icons::OPEN), self.t("Aç"), true)
                && let Err(e) = self.b.open_folder(&local)
            {
                self.toast(e);
            }
            if button(ui, None, self.t("Değiştir…"), true) {
                self.pick(Pick::Local(k));
            }
        });
        self.section(ui, icons::SPEED, "Hız sınırı");
        self.limit(ui, k, true, "Yalnızca bu hesap için; Ayarlar'daki toplam sınır da geçerlidir.");
        self.limit(ui, k, false, "Yalnızca bu hesap için.");
        self.section(ui, icons::USER, "Hesap");
        text(ui, self.t("CloudTide bu hesaba bağlanamadığında kullanın, örneğin parolanızı değiştirdikten sonra."), 12.0, p.muted);
        if button(ui, None, self.t("Yeniden oturum aç"), true) {
            if let Err(e) = self.b.sign_out(k) {
                self.toast(e);
            }
            self.cfg = self.b.config();
            self.open_sign_in(k);
        }
        ui.add_space(6.0);
        text(ui, self.t("CloudTide bu hesabı eşitlemeyi bırakır. Bu bilgisayardaki klasöre dokunulmaz."), 12.0, p.muted);
        if button(ui, Some(icons::LOGOUT), self.t("Oturumu kapat…"), true) {
            self.overlay = Some(Overlay::SignOut(k));
        }
    }

    /// Speed limit: a list of usual values, a field for others, and KB or MB.
    /// `k` = an account's own limit; "" = the overall one.
    fn limit(&mut self, ui: &mut Ui, k: &'static str, up: bool, what: &str) {
        let mut cfg = self.cfg.clone();
        let (kbps, unit) = match (k.is_empty(), up) {
            (true, true) => (&mut cfg.up_kbps, &mut cfg.up_unit),
            (true, false) => (&mut cfg.down_kbps, &mut cfg.down_unit),
            (false, true) => {
                let a = cfg.account_mut(k);
                (&mut a.up_kbps, &mut a.up_unit)
            }
            (false, false) => {
                let a = cfg.account_mut(k);
                (&mut a.down_kbps, &mut a.down_unit)
            }
        };
        let mb = unit != "kb";
        let (div, label, presets) = if mb { (1024, "MB", PRESET_MB) } else { (1, "KB", PRESET_KB) };
        let per_s = self.t("/sn");
        let is_preset = *kbps == 0 || (*kbps % div == 0 && presets.contains(&(*kbps / div)));
        let mut manual = self.manual.contains(&(k, up)) || !is_preset;
        ui.add_space(4.0);
        title(ui, self.t(if up { "Gönderme sınırı" } else { "Alma sınırı" }), 13.0, self.p.text);
        text(ui, self.t(what), 12.0, self.p.muted);
        ui.horizontal(|ui| {
            let now = match (manual, *kbps) {
                (true, _) => self.t("Manuel…"),
                (_, 0) => self.t("Sınırsız"),
                (_, v) => format!("{} {label}{per_s}", v / div),
            };
            ComboBox::from_id_salt(("limit", k, up)).selected_text(now).show_ui(ui, |ui| {
                for v in [0].into_iter().chain(presets) {
                    let s = if v == 0 { self.t("Sınırsız") } else { format!("{v} {label}{per_s}") };
                    if ui.selectable_label(!manual && *kbps == v * div, s).clicked() {
                        (*kbps, manual) = (v * div, false);
                    }
                }
                if ui.selectable_label(manual, self.t("Manuel…")).clicked() {
                    manual = true;
                }
            });
            if manual {
                let mut v = *kbps as f64 / div as f64;
                let field = egui::DragValue::new(&mut v).range(0.0..=100_000.0).speed(0.1).max_decimals(2).update_while_editing(false).suffix(format!(" {label}{per_s}"));
                if ui.add(field).changed() {
                    *kbps = (v * div as f64).round() as u64;
                }
            }
            if let Some(v) = segments(ui, &self.p, mb, &[(false, "KB".into()), (true, "MB".into())]) {
                *unit = if v { "mb" } else { "kb" }.into(); // the limit itself stays the same
            }
        });
        if manual {
            self.manual.insert((k, up));
        } else {
            self.manual.remove(&(k, up));
        }
        if cfg != self.cfg {
            self.save(ui.ctx(), cfg);
        }
    }

    // ---------- folder tree ----------

    /// The account's folders; the wizard's choices stay in the wizard until it is finished.
    fn folders(&mut self, ui: &mut Ui, k: &'static str, wizard: bool) {
        let p = self.p;
        match self.items.get(&(k, String::new())) {
            None => self.load_items(k, ""),
            Some(None) => _ = text(ui, self.t("Klasörler yükleniyor…"), 13.0, p.muted),
            Some(Some(Err(e))) => {
                text(ui, e, 13.0, p.err);
                if button(ui, None, self.t("Yeniden dene"), true) {
                    self.forget_items(k);
                }
            }
            Some(Some(Ok(items))) => {
                let items = items.clone();
                let mut modes = if wizard { self.wiz.modes.clone() } else { self.cfg.account(k).folders.clone() };
                let files: Vec<&str> = items.iter().filter(|i| !i.2).map(|i| &*i.0).collect();
                let before = modes.clone();
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    self.root_files(ui, k, &files, &mut modes);
                    for (name, has, _) in items.iter().filter(|i| i.2) {
                        self.folder_row(ui, k, name, name, *has, 0, &files, &mut modes);
                    }
                });
                if modes == before {
                } else if wizard {
                    self.wiz.modes = modes;
                } else {
                    let mut cfg = self.cfg.clone();
                    cfg.account_mut(k).folders = modes;
                    self.save(ui.ctx(), cfg);
                }
            }
        }
    }

    /// One line of the tree; returns whether its arrow was clicked and its response.
    #[allow(clippy::too_many_arguments)]
    fn tree_row(&self, ui: &mut Ui, id: egui::Id, name: &str, tag: Option<String>, depth: usize, open: Option<bool>, folder: bool, mode: Mode, selected: bool) -> (bool, Rect, egui::Response) {
        let p = &self.p;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let x = rect.left() + depth as f32 * 18.0;
        let left = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - MODES_W - 6.0, rect.bottom()));
        let r = ui.interact(left, id, Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, name));
        if !ui.is_rect_visible(rect) {
            return (false, rect, r);
        }
        if selected || r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 4.0, if selected { p.hover } else { p.raised });
        }
        let mid = rect.center().y;
        if let Some(open) = open {
            paint_icon(ui, if open { icons::CHEV_D } else { icons::CHEV_R }, 14.0, pos2(x + 9.0, mid), p.muted);
        }
        let (icon, color) = match (mode, folder) {
            (Mode::On, true) => (icons::FOLDER_ON, p.text),
            (Mode::On, false) => (icons::FILE_ON, p.text),
            (Mode::OnDemand, _) => (icons::CLOUD, p.accent),
            (_, true) => (icons::FOLDER, p.muted),
            (_, false) => (icons::FILE, p.muted),
        };
        paint_icon(ui, icon, 17.0, pos2(x + 28.0, mid), color);
        let text_rect = left.with_min_x(x + 42.0);
        ui.scope_builder(UiBuilder::new().max_rect(text_rect).layout(Layout::left_to_right(Align::Center)), |ui| {
            let s = match tag {
                Some(tag) => format!("{name}  ({tag})"),
                None => name.to_string(),
            };
            ui.add(Label::new(RichText::new(s).color(if mode == Mode::Off { p.muted } else { p.text })).truncate());
        });
        (r.clicked(), rect, r)
    }

    #[allow(clippy::too_many_arguments)]
    fn folder_row(&mut self, ui: &mut Ui, k: &'static str, path: &str, name: &str, has: bool, depth: usize, files: &[&str], modes: &mut BTreeMap<String, Mode>) {
        let key = (k, path.to_string());
        let m = mode_of(modes, path);
        let below = format!("{path}/");
        let partly = m == Mode::Off && modes.iter().any(|(q, v)| q.starts_with(&below) && *v != Mode::Off);
        let open = self.expanded.contains(&key);
        let id = ui.scope_id().with(&key);
        let (clicked, rect, _) = self.tree_row(ui, id, name, partly.then(|| self.t("kısmen")), depth, has.then_some(open), true, m, false);
        if let Some(v) = mode_buttons(ui, &self.p, rect, id, m, &self.cfg.lang) {
            set_mode(modes, path, v, files, &[]);
        }
        if clicked && has {
            if open {
                self.expanded.remove(&key);
            } else {
                self.expanded.insert(key.clone());
                if !matches!(self.items.get(&key), Some(Some(Ok(_)))) {
                    self.load_items(k, path);
                }
            }
        }
        if !open {
            return;
        }
        let note = |ui: &mut Ui, s: String, color| {
            ui.horizontal(|ui| {
                ui.add_space(42.0 + (depth + 1) as f32 * 18.0);
                text(ui, s, 12.0, color);
            });
        };
        match self.items.get(&key) {
            None | Some(None) => note(ui, self.t("Yükleniyor…"), self.p.muted),
            Some(Some(Err(e))) => note(ui, e.clone(), self.p.err),
            Some(Some(Ok(kids))) => {
                let kids: Vec<_> = kids.iter().filter(|c| c.2).cloned().collect();
                if kids.is_empty() {
                    note(ui, self.t("Alt klasör yok"), self.p.muted);
                }
                for (n, has, _) in kids {
                    self.folder_row(ui, k, &format!("{path}/{n}"), &n, has, depth + 1, files, modes);
                }
            }
        }
    }

    /// The files in the root: one setting for all, or each its own; select several to set them at once.
    fn root_files(&mut self, ui: &mut Ui, k: &'static str, files: &[&str], modes: &mut BTreeMap<String, Mode>) {
        let key = (k, String::new());
        let root = modes.get("").copied().unwrap_or(Mode::Off);
        let own = files.iter().filter(|f| modes.get(**f).is_some_and(|m| *m != root)).count();
        let open = self.expanded.contains(&key);
        let id = ui.scope_id().with(&key);
        let name = self.t("Kök klasördeki dosyalar") + &if own == 0 { format!(" ({})", files.len()) } else { String::new() };
        let tag = (own > 0).then(|| self.tv("{n} ayrı ayarlı", &[("n", &own.to_string())]));
        let (clicked, rect, _) = self.tree_row(ui, id, &name, tag, 0, (!files.is_empty()).then_some(open), false, root, false);
        if let Some(v) = mode_buttons(ui, &self.p, rect, id, root, &self.cfg.lang) {
            set_mode(modes, "", v, files, &[]);
        }
        if clicked && !files.is_empty() && !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        if !open {
            return;
        }
        let picked: Vec<&str> = files.iter().copied().filter(|f| self.picked.contains(&(k, f.to_string()))).collect();
        ui.add_space(4.0);
        let count = if picked.is_empty() { String::new() } else { self.tv("{n} dosya seçili", &[("n", &picked.len().to_string())]) + " · " };
        text(ui, count + &self.t("Shift ile aralık, Ctrl ile tek tek seçin; seçili bir dosyanın ayarını değiştirmek hepsini değiştirir."), 12.0, self.p.muted);
        ui.add_space(4.0);
        let all = picked.len() == files.len();
        if button(ui, None, self.t(if all { "Seçimi temizle" } else { "Tümünü seç" }), true) {
            self.picked.retain(|(a, _)| *a != k);
            if !all {
                self.picked.extend(files.iter().map(|f| (k, f.to_string())));
            }
        }
        for f in files {
            let m = modes.get(*f).copied().unwrap_or(root);
            let id = id.with(f);
            let (clicked, rect, _) = self.tree_row(ui, id, f, None, 1, None, false, m, picked.contains(f));
            if let Some(v) = mode_buttons(ui, &self.p, rect, id, m, &self.cfg.lang) {
                set_mode(modes, f, v, files, &picked);
            }
            if clicked {
                self.pick_file(k, files, f, ui.input(|i| i.modifiers));
            }
        }
        ui.add_space(6.0);
    }

    /// Explorer-style selection: click, Ctrl+click, Shift+click.
    fn pick_file(&mut self, k: &'static str, files: &[&str], f: &str, keys: egui::Modifiers) {
        let at = |n: &str| files.iter().position(|x| *x == n);
        let id = (k, f.to_string());
        let anchor = self.anchor.as_deref().and_then(at).filter(|_| keys.shift);
        if let (Some(a), Some(b)) = (anchor, at(f)) {
            if !keys.command {
                self.picked.clear();
            }
            self.picked.extend(files[a.min(b)..=a.max(b)].iter().map(|x| (k, x.to_string())));
            return;
        }
        let was = self.picked.contains(&id);
        if !keys.command {
            let only = was && self.picked.len() == 1;
            self.picked.clear();
            if !only {
                self.picked.insert(id);
            }
        } else if was {
            self.picked.remove(&id);
        } else {
            self.picked.insert(id);
        }
        self.anchor = Some(f.into());
    }

    fn pick(&mut self, what: Pick) {
        self.pick = Some(what);
        self.b.start(Request::PickFolder);
    }

    // ---------- settings ----------

    fn settings(&mut self, ui: &mut Ui) {
        let p = self.p;
        title(ui, self.t("Ayarlar"), 19.0, p.text);
        let mut cfg = self.cfg.clone();

        self.section(ui, icons::SYNC, "Eşitleme");
        self.row(ui, &self.t("Eşitleme aralığı"), &self.t("CloudTide'in her hesapta değişiklikleri ne sıklıkla denetlediği."), 96.0, |ui| {
            let n = |v: u32| self.tv("{n} dk", &[("n", &v.to_string())]);
            ComboBox::from_id_salt("interval").width(80.0).selected_text(n(cfg.interval_min)).show_ui(ui, |ui| {
                for v in [5, 10, 15, 30, 60] {
                    ui.selectable_value(&mut cfg.interval_min, v, n(v));
                }
            });
        });
        let sw = |me: &Self, ui: &mut Ui, on: &mut bool, enabled: bool, name: &str, what: &str| {
            let name = me.t(name);
            me.row(ui, &name, &me.t(what), 42.0, |ui| switch(ui, &p, on, enabled, &name));
        };
        sw(self, ui, &mut cfg.start_at_login, true, "Oturum açılınca başlat", "CloudTide, bu bilgisayarda oturum açtığınızda başlar; dosyalarınız eşitlenmiş kalır.");
        let login = cfg.start_at_login;
        sw(self, ui, &mut cfg.start_minimized, login, "Simge durumunda başlat", "Windows ile başladığında pencere açılmaz; CloudTide tepside çalışır.");

        self.section(ui, icons::CLOCK, "Zamanlama");
        sw(self, ui, &mut cfg.schedule_on, true, "Yalnızca belirli saatlerde eşitle", "Saat dışında aktarımlar duraklar, saat gelince kaldığı yerden sürer.");
        if cfg.schedule_on {
            ui.horizontal_wrapped(|ui| {
                for (name, week) in schedules() {
                    if button(ui, None, self.t(name), true) {
                        cfg.schedule = week;
                    }
                }
            });
            self.week(ui, &mut cfg.schedule);
            let n: u32 = cfg.schedule.iter().map(|m| m.count_ones()).sum();
            text(ui, self.tv("Haftada {n} / 168 saat serbest", &[("n", &n.to_string())]), 12.0, p.text);
            text(ui, self.t("Dolu saatlerde eşitleme serbest. Sürükleyerek boyayın; gün veya saat başlığına tıklayınca tüm satır / sütun değişir. Turuncu çerçeve şu anki saat."), 12.0, p.muted);
        }

        self.section(ui, icons::PALETTE, "Görünüm");
        self.row(ui, &self.t("Dil"), &self.t("Uygulamanın dili."), 116.0, |ui| {
            let now = i18n::LANGS.iter().find(|l| l.0 == cfg.lang).map_or("", |l| l.1);
            ComboBox::from_id_salt("lang").width(100.0).selected_text(now).show_ui(ui, |ui| {
                for (v, name) in i18n::LANGS {
                    ui.selectable_value(&mut cfg.lang, v.to_string(), name);
                }
            });
        });
        let light = cfg.theme == "light";
        self.row(ui, &self.t("Tema"), &self.t("Siyah veya açık renkli arayüz."), 150.0, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                if let Some(v) = segments(ui, &p, light, &[(false, self.t("Siyah")), (true, self.t("Açık"))]) {
                    cfg.theme = if v { "light" } else { "black" }.into();
                }
            });
        });

        self.section(ui, icons::DOWNLOAD, "Güncellemeler");
        sw(self, ui, &mut cfg.auto_update, true, "Otomatik denetle", "Günde bir kez yeni sürüm olup olmadığına bakar; kurmadan önce sorar.");
        // Saved once the mouse is up, so painting the week does not write the file for every cell.
        if self.paint.is_some() && ui.input(|i| i.pointer.primary_down()) {
            self.cfg.schedule = cfg.schedule.clone();
        } else if cfg != self.cfg || self.paint.take().is_some() {
            self.save(ui.ctx(), cfg);
        }
        ui.add_space(4.0);
        title(ui, self.tv("Sürüm {v}", &[("v", &fmt_version(&self.version))]), 13.0, p.text);
        match self.update.clone() {
            Some(v) => {
                text(ui, self.tv("Yeni sürüm hazır: {v}", &[("v", &fmt_version(&v))]), 12.0, p.accent);
                if primary(ui, &p, self.t("Güncelle ve yeniden başlat"), !self.updating) {
                    self.install_update();
                }
            }
            None => {
                text(ui, self.t("Yeni sürümler GitHub'dan imzalı olarak indirilir."), 12.0, p.muted);
                if button(ui, None, self.t("Güncellemeleri denetle"), !self.updating) {
                    self.updating = true;
                    self.b.start(Request::CheckUpdate);
                }
            }
        }

        self.section(ui, icons::SPEED, "Toplam hız sınırı");
        text(ui, self.t("Tüm hesaplar birlikte. Her hesabın kendi sınırı, hesabın Ayarlar sekmesindedir."), 12.0, p.muted);
        self.limit(ui, "", true, "Değişiklik süren aktarıma hemen uygulanır.");
        self.limit(ui, "", false, "İndirmeler için.");

        ui.add_space(14.0);
        line(ui, &p);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, Some(icons::PLUS), self.t("Hesap ekle"), true) {
                self.open_wizard(1, None);
            }
            if button(ui, Some(icons::COFFEE), self.t("Destek ol"), true) {
                self.overlay = Some(Overlay::Support);
            }
        });
        text(ui, self.tv("Ayar dosyası: {path}", &[("path", r"%APPDATA%\CloudTide\config.json")]), 12.0, p.muted);
    }

    /// 7 x 24 cells: drag to paint, click a day or an hour to change the whole line.
    fn week(&mut self, ui: &mut Ui, week: &mut [u32]) {
        let p = self.p;
        let (label, row, head) = (34.0, 20.0, 16.0);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), head + 7.0 * row), Sense::click_and_drag());
        let w = (rect.width() - label) / 24.0;
        let cell = |d: usize, h: u32| Rect::from_min_size(pos2(rect.left() + label + h as f32 * w, rect.top() + head + d as f32 * row), vec2(w, row));
        let font = egui::FontId::proportional(11.0);
        let now = chrono::Local::now();
        let (today, hour) = (now.weekday().num_days_from_monday() as usize, now.hour());
        for h in (0..24).step_by(3) {
            ui.painter().text(pos2(cell(0, h).left(), rect.top()), egui::Align2::LEFT_TOP, format!("{h:02}"), font.clone(), p.muted);
        }
        for (d, name) in day_names(&self.cfg.lang).into_iter().enumerate() {
            ui.painter().text(pos2(rect.left(), cell(d, 0).center().y), egui::Align2::LEFT_CENTER, name, font.clone(), p.muted);
            for h in 0..24 {
                let c = cell(d, h).shrink(1.0);
                ui.painter().rect_filled(c, 2.0, if week[d] >> h & 1 == 1 { p.text } else { p.hover });
            }
        }
        ui.painter().rect_stroke(cell(today, hour), 2.0, (2.0, p.accent), egui::StrokeKind::Inside);
        let Some(at) = r.interact_pointer_pos() else { return };
        let (dx, dy) = ((at.x - rect.left() - label) / w, (at.y - rect.top() - head) / row);
        let (d, h) = ((0.0..7.0).contains(&dy).then_some(dy as usize), (0.0..24.0).contains(&dx).then_some(dx as u32));
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        match (d, h) {
            (Some(d), Some(h)) => {
                if pressed {
                    self.paint = Some(week[d] >> h & 1 == 0);
                }
                match self.paint {
                    Some(true) => week[d] |= 1 << h,
                    Some(false) => week[d] &= !(1 << h),
                    None => {}
                }
            }
            (Some(d), None) if pressed => week[d] = if week[d] == ALL_DAY { 0 } else { ALL_DAY },
            (None, Some(h)) if pressed => {
                let full = week.iter().all(|m| m >> h & 1 == 1);
                for m in week {
                    *m = if full { *m & !(1 << h) } else { *m | 1 << h };
                }
            }
            _ => {}
        }
    }

    // ---------- sign-in ----------

    pub fn open_sign_in(&mut self, k: &'static str) {
        self.sign = SignIn::default();
        self.overlay = Some(Overlay::SignIn(k));
    }

    fn sign_in_page(&mut self, ui: &mut Ui, k: &'static str) {
        title(ui, self.tv("Oturum aç: {name}", &[("name", &self.name(k))]), 19.0, self.p.text);
        ui.add_space(8.0);
        self.sign_in_form(ui, k);
        ui.add_space(14.0);
        if button(ui, None, self.t("Kapat"), true) {
            self.sign = SignIn::default();
            self.overlay = None;
        }
    }

    fn sign_in_form(&mut self, ui: &mut Ui, k: &'static str) {
        let p = self.p;
        let busy = self.sign.busy;
        // Apple may wait for an approval on the iPhone; say so once it takes long.
        let slow = busy.is_some_and(|at| at.elapsed().as_secs() >= 5);
        let enter = |r: &egui::Response| r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if k != "icloud" {
            text(
                ui,
                self.t(if k == "onedrive" {
                    "Kişisel Microsoft hesabınızla oturum açın; CloudTide klasörlerinizi listeler."
                } else {
                    "İş veya okul hesabınızla oturum açın. Şirketiniz uygulama onayını kısıtladıysa BT yöneticinizin onayı gerekebilir."
                }),
                13.0,
                p.muted,
            );
            if let Some(url) = self.sign.url.clone().filter(|_| busy.is_some()) {
                title(ui, self.t("Tarayıcıda Microsoft oturum açma sayfası açıldı."), 13.0, p.text);
                text(ui, self.t("Hesabınızı seçip oturum açın; bitince bu pencere kendiliğinden ilerler."), 13.0, p.muted);
                text(ui, self.t("Sayfa açılmadıysa bağlantıyı kopyalayıp tarayıcıya yapıştırın:"), 13.0, p.muted);
                if button(ui, None, self.t("Bağlantıyı kopyala"), true) {
                    ui.ctx().copy_text(url);
                }
            } else if busy.is_some() {
                text(ui, self.t("Microsoft ile bağlantı kuruluyor…"), 13.0, p.muted);
            } else if primary(ui, &p, self.t("Microsoft ile oturum aç"), true) {
                self.sign = SignIn { busy: Some(Instant::now()), ..Default::default() };
                self.b.start(Request::SignIn(k));
            }
        } else if self.sign.needs_code {
            text(ui, self.t("iPhone, iPad veya Mac'inize gelen 6 haneli kodu girin."), 13.0, p.text);
            let r = ui.add_enabled(busy.is_none(), TextEdit::singleline(&mut self.sign.code).hint_text("000000").char_limit(6).desired_width(120.0).margin(vec2(10.0, 7.0)));
            if self.sign.code.is_empty() && busy.is_none() && self.sign.err.is_empty() {
                r.request_focus();
            }
            if (primary(ui, &p, self.t("Doğrula"), busy.is_none()) || enter(&r)) && busy.is_none() {
                self.sign.busy = Some(Instant::now());
                self.sign.err.clear();
                self.b.start(Request::AppleCode(self.sign.code.trim().into()));
            }
            if slow {
                text(ui, self.t("Kod kabul edildi. iPhone'da iCloud verilerine web'den erişim onayı bekleniyor (en çok 5 dakika)…"), 12.0, p.muted);
            }
        } else {
            let label = text(ui, "Apple ID", 13.0, p.text);
            let wide = ui.available_width().min(340.0);
            ui.add_enabled(busy.is_none(), TextEdit::singleline(&mut self.sign.id).desired_width(wide).margin(vec2(10.0, 7.0))).labelled_by(label.id);
            let label = text(ui, self.t("Parola"), 13.0, p.text);
            let r = ui.add_enabled(busy.is_none(), TextEdit::singleline(&mut self.sign.password).password(true).desired_width(wide).margin(vec2(10.0, 7.0))).labelled_by(label.id);
            ui.add_space(4.0);
            if (primary(ui, &p, self.t("Oturum aç"), busy.is_none()) || enter(&r)) && busy.is_none() {
                if self.sign.id.trim().is_empty() || self.sign.password.is_empty() {
                    self.sign.err = self.t("Apple ID ve parolayı girin.");
                } else {
                    self.sign.busy = Some(Instant::now());
                    self.sign.err.clear();
                    let password = std::mem::take(&mut self.sign.password);
                    self.b.start(Request::AppleSignIn { id: self.sign.id.trim().into(), password });
                }
            }
            if slow {
                text(ui, self.t("Apple'dan yanıt bekleniyor. iPhone'da bir onay çıkarsa izin verin (en çok 5 dakika)…"), 12.0, p.muted);
            }
            ui.add_space(4.0);
            text(ui, self.t("Parolanız yalnızca Apple'ın doğrulaması için kullanılır ve saklanmaz. Gelişmiş Veri Koruması açıksa iPhone'da Ayarlar › Apple ID › iCloud › \"iCloud Verilerine Web'den Eriş\" açık olmalı."), 12.0, p.muted);
        }
        if !self.sign.err.is_empty() {
            text(ui, &self.sign.err, 13.0, p.err);
        }
    }

    fn sign_out_page(&mut self, ui: &mut Ui, k: &'static str) {
        title(ui, self.t("Oturumu kapat"), 19.0, self.p.text);
        text(ui, self.tv("CloudTide {name} hesabını eşitlemeyi bırakır. Bu bilgisayardaki klasör ve dosyalar olduğu gibi kalır.", &[("name", &self.name(k))]), 13.0, self.p.text);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primary(ui, &self.p, self.t("Oturumu kapat"), true) {
                if let Err(e) = self.b.sign_out(k) {
                    self.toast(e);
                }
                self.cfg = self.b.config();
                self.quota.remove(k);
                self.forget_items(k);
                self.overlay = None;
                self.page = Page::Home;
            }
            if button(ui, None, self.t("Vazgeç"), true) {
                self.overlay = None;
            }
        });
    }

    fn support(&mut self, ui: &mut Ui) {
        let p = self.p;
        ui.add(img(icons::COFFEE, 44.0, p.accent));
        title(ui, self.t("CloudTide'a destek ol"), 19.0, p.text);
        text(ui, self.t("CloudTide'ı boş zamanlarımda, eşitlemeyi istediğim an durdurabilmek için geliştiriyorum. Reklam yok, abonelik yok, verilerinizi kimseyle paylaşmıyor."), 13.0, p.text);
        text(ui, self.t("İşinize yaradıysa bir kahve ısmarlayarak destek olabilirsiniz. Her destek yeni özelliklere ve daha fazla bulut hizmetine zaman ayırmamı sağlıyor."), 13.0, p.text);
        text(ui, self.t("Kahve şart değil: GitHub'da projeye bir yıldız vermeniz de daha çok kişiye ulaşmasını sağlar."), 13.0, p.text);
        let mut link = None;
        ui.horizontal_wrapped(|ui| {
            if primary(ui, &p, self.t("Bir kahve ısmarla"), true) {
                link = Some("coffee");
            }
            if button(ui, Some(icons::STAR), self.t("GitHub'da yıldız ver"), true) {
                link = Some("star");
            }
        });
        ui.add_space(8.0);
        text(ui, self.t("Bir hata mı buldunuz, bir fikriniz ya da sorunuz mu var? GitHub'a yazın:"), 13.0, p.muted);
        ui.horizontal_wrapped(|ui| {
            for (icon, s, l) in [(icons::BUG, "Hata bildir", "bug"), (icons::BULB, "İstek / öneri", "feature"), (icons::QUESTION, "Soru sor", "question")] {
                if button(ui, Some(icon), self.t(s), true) {
                    link = Some(l);
                }
            }
        });
        text(ui, self.t("Teşekkürler, iyi ki varsınız!"), 13.0, p.muted);
        ui.add_space(8.0);
        let close = button(ui, None, self.t("Belki sonra"), true);
        if let Some(Err(e)) = link.map(|l| self.b.open_support(l)) {
            self.toast(e);
        }
        if close || link.is_some() {
            self.overlay = None;
        }
    }

    // ---------- files deleted here: ask what to do ----------

    fn choice(&self, ui: &mut Ui, icon: icons::Icon, name: &str, what: &str, on: bool) -> bool {
        let p = &self.p;
        let r = ui.scope_builder(UiBuilder::new().id_salt(name).sense(Sense::click()), |ui| {
            let r = ui.response();
            let edge = if on || r.hovered() || r.has_focus() { p.text } else { p.border };
            Frame::new().fill(p.raised).stroke(Stroke::new(1.0, edge)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add(img(icon, 22.0, p.text));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        title(ui, name, 14.0, p.text);
                        text(ui, what, 12.0, p.muted);
                    });
                });
            });
        });
        r.response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        r.response.clicked()
    }

    fn ask(&mut self, ui: &mut Ui, second: bool) {
        let p = self.p;
        let Some((acct, files)) = self.asks.iter().find(|(_, l)| !l.is_empty()).map(|(k, l)| (k.clone(), l.clone())) else {
            self.overlay = None;
            return;
        };
        let name = self.name(&acct);
        title(ui, self.t("Bu bilgisayardan silinen dosyalar"), 19.0, p.text);
        text(ui, self.tv("{name} · {n} dosya. Seçiminize göre davranılacak.", &[("name", &name), ("n", &files.len().to_string())]), 13.0, p.muted);
        for f in files.iter().take(8) {
            ui.add(Label::new(RichText::new(f).color(p.text)).truncate()).on_hover_text(f);
        }
        if files.len() > 8 {
            text(ui, self.tv("ve {n} dosya daha", &[("n", &(files.len() - 8).to_string())]), 12.0, p.muted);
        }
        ui.add_space(8.0);
        let mut answer = None;
        if !second {
            if self.choice(ui, icons::MONITOR, &self.t("Yalnızca bilgisayardan sil"), &self.t("Bulutta kalır."), false) {
                self.overlay = Some(Overlay::Ask(true));
            }
            let what = self.tv("{name} içinden de silinir; bulutun çöp kutusundan geri alınabilir.", &[("name", &name)]);
            if self.choice(ui, icons::TRASH, &self.t("Her iki yerden sil"), &what, false) {
                answer = Some("both");
            }
        } else {
            if self.choice(ui, icons::CLOUD, &self.t("Online kalsın"), &self.t("Gezgin'de bulut simgesiyle görünür, yer kaplamaz; açınca iner."), false) {
                answer = Some("online");
            }
            if self.choice(ui, icons::OFF, &self.t("Eşitlemeden çıkar"), &self.t("Bulutta kalır, bu bilgisayarda görünmez."), false) {
                answer = Some("off");
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if second && button(ui, None, self.t("Geri"), true) {
                self.overlay = Some(Overlay::Ask(false));
            }
            if button(ui, None, self.t("Sonra karar ver"), true) {
                self.overlay = None;
            }
        });
        if let Some(a) = answer {
            match self.b.answer_delete(&acct, files, a) {
                Ok(()) => {
                    self.cfg = self.b.config();
                    self.open_ask(); // the next account, if any
                }
                Err(e) => self.toast(e),
            }
        }
    }

    // ---------- setup wizard ----------

    pub fn open_wizard(&mut self, step: usize, acct: Option<&'static str>) {
        // Offers the first account that is not connected yet.
        let k = acct.or_else(|| ACCOUNTS.into_iter().find(|k| !self.cfg.account(k).connected)).unwrap_or("onedrive");
        self.wiz = Wizard { step, root: self.cfg.drive_root.clone(), ..Default::default() };
        self.wizard_account(k);
        self.sign = SignIn::default();
        self.overlay = Some(Overlay::Wizard);
    }

    fn wizard_account(&mut self, k: &'static str) {
        let a = self.cfg.account(k);
        let (local, modes) = (a.local.clone(), a.folders.clone());
        self.wiz.acct = k;
        self.wiz.touched = !local.is_empty();
        self.wiz.local = if local.is_empty() { self.default_local(k) } else { local };
        self.wiz.modes = modes;
    }

    fn wizard(&mut self, ui: &mut Ui) {
        const STEPS: usize = 5;
        let (p, k, step) = (self.p, self.wiz.acct, self.wiz.step);
        let name = self.name(k);
        let head = match step {
            0 => self.t("CloudTide'e hoş geldin"),
            1 => self.t("Hangi hesabı ekleyelim?"),
            2 => self.tv("Oturum aç: {name}", &[("name", &name)]),
            3 => self.t("Eşitlenecek klasörler"),
            _ => self.t("Her şey hazır"),
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for i in 0..STEPS {
                let (r, _) = ui.allocate_exact_size(vec2(28.0, 4.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, if i <= step { p.accent } else { p.line });
            }
        });
        ui.add_space(6.0);
        title(ui, head, 20.0, p.text);
        ui.add_space(4.0);
        let folder_label = self.tv("{name} klasörü", &[("name", &name)]);
        match step {
            0 => {
                text(ui, self.t("CloudTide, OneDrive ve iCloud Drive'ı bu bilgisayardaki klasörlerle eşitler. Eşitleme istediğiniz an duraklatılabilir; hız sınırı ve eşitleme saatlerini Ayarlar'dan belirlersiniz."), 13.0, p.text);
                self.row(ui, &self.t("Dil"), "", 116.0, |_| {});
                let mut cfg = self.cfg.clone();
                ComboBox::from_id_salt("w-lang").selected_text(i18n::LANGS.iter().find(|l| l.0 == cfg.lang).map_or("", |l| l.1)).show_ui(ui, |ui| {
                    for (v, name) in i18n::LANGS {
                        ui.selectable_value(&mut cfg.lang, v.to_string(), name);
                    }
                });
                if cfg != self.cfg {
                    self.save(ui.ctx(), cfg);
                }
                self.row(ui, &self.t("Drive klasörü"), &self.t("Hesapların klasörleri bunun altına oluşturulur."), 0.0, |_| {});
                text(ui, &self.wiz.root, 13.0, p.text);
                if button(ui, None, self.t("Değiştir…"), true) {
                    self.pick(Pick::Root);
                }
            }
            1 => {
                for (key, what) in [
                    ("onedrive", "Kişisel Microsoft hesabı ile"),
                    ("onedrive_business", "İş veya okul hesabı ile (Microsoft 365)"),
                    ("icloud", "Apple ID ile"),
                ] {
                    let tick = if self.cfg.account(key).connected { " ✓" } else { "" };
                    if self.choice(ui, acct_icon(key), &(self.name(key) + tick), &self.t(what), k == key) {
                        self.wizard_account(key);
                        self.sign = SignIn::default();
                    }
                }
            }
            2 if self.cfg.account(k).connected => {
                title(ui, self.t("Oturum açık ✓"), 14.0, p.text);
                text(ui, self.t("İleri ile klasör seçimine geçin."), 13.0, p.muted);
            }
            2 => self.sign_in_form(ui, k),
            3 => {
                self.row(ui, &folder_label, &self.t("Bu bilgisayarda dosyaların duracağı yer."), 0.0, |_| {});
                text(ui, &self.wiz.local, 13.0, p.text);
                if button(ui, None, self.t("Değiştir…"), true) {
                    self.pick(Pick::WizardLocal);
                }
                ui.add_space(6.0);
                line(ui, &p);
                ui.horizontal(|ui| {
                    for (s, m) in [("Tümünü aç", Mode::On), ("Tümünü kapat", Mode::Off)] {
                        if button(ui, None, self.t(s), true)
                            && let Some(Some(Ok(items))) = self.items.get(&(k, String::new()))
                        {
                            self.wiz.modes = items.iter().filter(|i| i.2).map(|i| (i.0.clone(), m)).chain([(String::new(), m)]).collect();
                        }
                    }
                });
                self.folders(ui, k, true);
            }
            _ => {
                let on = self.wiz.modes.values().filter(|m| **m != Mode::Off).count();
                self.row(ui, &self.t("Drive klasörü"), &self.wiz.root, 0.0, |_| {});
                self.row(ui, &folder_label, &self.wiz.local, 0.0, |_| {});
                self.row(ui, &self.t("Eşitlenecek klasör"), &on.to_string(), 0.0, |_| {});
                ui.add_space(6.0);
                text(ui, self.t("Bitir'e bastığınızda seçimler kaydedilir ve açık klasörler hemen eşitlenmeye başlar. Silinen dosyalar her iki tarafta da geri dönüşüm kutusuna gider."), 13.0, p.muted);
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if step > 0 && button(ui, None, self.t("Geri"), true) {
                self.wiz.step -= 1;
            }
            let ready = step != 2 || self.cfg.account(k).connected;
            if step + 1 < STEPS {
                if primary(ui, &p, self.t("İleri"), ready) {
                    self.wiz.step += 1;
                }
            } else if primary(ui, &p, self.t("Bitir"), true) {
                let mut cfg = self.cfg.clone();
                (cfg.drive_root, cfg.setup_done) = (self.wiz.root.clone(), true);
                let a = cfg.account_mut(k);
                (a.local, a.folders) = (self.wiz.local.clone(), std::mem::take(&mut self.wiz.modes));
                self.save(ui.ctx(), cfg);
                self.overlay = None;
                self.page = Page::Home;
                self.b.sync_now();
            }
            if self.cfg.setup_done && button(ui, None, self.t("Kapat"), true) {
                self.overlay = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes(l: &[(&str, Mode)]) -> BTreeMap<String, Mode> {
        l.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn folder_rules() {
        use Mode::*;
        let mut m = modes(&[("A", On), ("A/x", Off), ("AB", Off)]);
        assert_eq!(mode_of(&m, "A/x/y"), Off);
        assert_eq!(mode_of(&m, "A/z"), On);
        set_mode(&mut m, "A/z", OnDemand, &[], &[]);
        set_mode(&mut m, "A/x", On, &[], &[]); // same as its parent: no rule of its own
        assert_eq!(m, modes(&[("A", On), ("A/z", OnDemand), ("AB", Off)]));
        set_mode(&mut m, "A", Off, &[], &[]); // clears what is below, not its neighbour
        assert_eq!(m, modes(&[("A", Off), ("AB", Off)]));
    }

    #[test]
    fn root_file_rules() {
        use Mode::*;
        let files = ["1", "2", "3"];
        let mut m = modes(&[("", Off)]);
        set_mode(&mut m, "1", On, &files, &["1", "2"]);
        assert_eq!(m, modes(&[("", Off), ("1", On), ("2", On)]));
        set_mode(&mut m, "3", OnDemand, &files, &["1", "2"]); // not selected: only itself
        assert_eq!(m["3"], OnDemand);
        set_mode(&mut m, "", On, &files, &[]);
        assert_eq!(m, modes(&[("", On)]));
    }

    #[test]
    fn schedule_presets() {
        assert_eq!(hours(22, 7).count_ones(), 9);
        assert!(allowed(&schedules()[2].1, 0, 18) && !allowed(&schedules()[2].1, 0, 8));
    }
}
