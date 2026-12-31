//! Colors, fonts and the few controls egui does not have.
use crate::Mode;
use crate::icons::{self, Icon};
use egui::{
    Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Image, Label, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    TextStyle, Ui, Vec2, WidgetInfo, Role, pos2, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    /// Borders of controls: at least 3:1 against `bg`.
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub err: Color32,
    pub hero: Color32,
    pub hero_track: Color32,
    pub hero_accent: Color32,
}

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const BLACK: Pal = Pal {
    bg: c(0x000000),
    raised: c(0x161618),
    hover: c(0x26262a),
    line: c(0x2a2a2e),
    border: c(0x6a6a72),
    text: c(0xf4f4f6),
    muted: c(0xa6a6ae),
    accent: c(0xffb570),
    err: c(0xff9a90),
    hero: c(0x161618),
    hero_track: c(0x34343a),
    hero_accent: c(0xffb570),
};

pub const LIGHT: Pal = Pal {
    bg: c(0xffffff),
    raised: c(0xeef2f8),
    hover: c(0xdfe6f1),
    line: c(0xd9dfe8),
    border: c(0x7d889c),
    text: c(0x1b2a4a),
    muted: c(0x4b5870),
    accent: c(0xc2410c),
    err: c(0xb3261e),
    hero: c(0x1b2a4a),
    hero_track: c(0x40517a),
    hero_accent: c(0xffb570),
};

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn install_fonts(ctx: &egui::Context) {
    let win = std::env::var("WINDIR").unwrap_or_default();
    let read = |names: &[&str]| names.iter().find_map(|n| std::fs::read(n).ok());
    let regular = read(&[&format!("{win}/Fonts/segoeui.ttf"), "/usr/share/fonts/opentype/inter/Inter-Regular.otf"]);
    let semibold = read(&[&format!("{win}/Fonts/seguisb.ttf"), &format!("{win}/Fonts/segoeuib.ttf"), "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"]);
    let mut f = FontDefinitions::default();
    let base = f.families[&FontFamily::Proportional].clone();
    for (family, data) in [(FontFamily::Proportional, regular), (bold(), semibold)] {
        let mut list = base.clone();
        if let Some(data) = data {
            let name = format!("{family}");
            f.font_data.insert(name.clone(), Arc::new(FontData::from_owned(data)));
            list.insert(0, name);
        }
        f.families.insert(family, list);
    }
    ctx.set_fonts(f);
}

pub fn apply_style(ctx: &egui::Context, p: &Pal, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.text_styles = [(TextStyle::Body, 13.0), (TextStyle::Button, 13.0), (TextStyle::Small, 12.0), (TextStyle::Heading, 19.0), (TextStyle::Monospace, 12.0)]
            .map(|(t, n)| (t, FontId::proportional(n)))
            .into();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size = vec2(36.0, 30.0);
        s.spacing.combo_width = 96.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.45;
        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.raised;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.extreme_bg_color = p.bg;
        v.weak_text_color = Some(p.muted);
        v.hyperlink_color = p.accent;
        v.error_fg_color = p.err;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(1.0, p.bg);
        v.popup_shadow = egui::Shadow::NONE;
        let w = &mut v.widgets;
        for (x, fill, edge) in [
            (&mut w.noninteractive, p.bg, p.line),
            (&mut w.inactive, p.raised, p.border),
            (&mut w.hovered, p.hover, p.text),
            (&mut w.active, p.hover, p.text),
            (&mut w.open, p.hover, p.text),
        ] {
            x.bg_fill = fill;
            x.weak_bg_fill = fill;
            x.bg_stroke = Stroke::new(1.0, edge);
            x.fg_stroke = Stroke::new(1.0, p.text);
            x.corner_radius = CornerRadius::same(6);
            x.expansion = 0.0;
        }
    });
}

pub fn img(icon: Icon, size: f32, color: Color32) -> Image<'static> {
    Image::from_bytes(icon.0, icon.1).fit_to_exact_size(Vec2::splat(size)).tint(color)
}

pub fn paint_icon(ui: &Ui, icon: Icon, size: f32, center: egui::Pos2, color: Color32) {
    img(icon, size, color).paint_at(ui, Rect::from_center_size(center, Vec2::splat(size)));
}

pub fn text(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(s).size(size).color(color)).wrap())
}

pub fn title(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(s).size(size).color(color).family(bold())).wrap())
}

pub fn button(ui: &mut Ui, icon: Option<Icon>, s: impl Into<String>, on: bool) -> bool {
    let color = ui.visuals().text_color();
    let img = icon.map(|i| img(i, 15.0, color));
    ui.add_enabled(on, Button::opt_image_and_text(img, Some(RichText::new(s).into()))).clicked()
}

/// The page's main action: filled with the text color.
pub fn primary(ui: &mut Ui, p: &Pal, s: impl Into<String>, on: bool) -> bool {
    ui.add_enabled(on, Button::new(RichText::new(s).color(p.bg).family(bold())).fill(p.text)).clicked()
}

fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect, 6.0, Stroke::new(1.5, ui.visuals().text_color()), StrokeKind::Inside);
    }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
    if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    paint_icon(ui, icon, 17.0, rect.center(), ui.visuals().text_color());
    focus_ring(ui, &r);
    r.on_hover_text(tip).clicked()
}

/// One item of the bottom bar: icon above text.
pub fn nav_button(ui: &mut Ui, p: &Pal, icon: Icon, label: &str, w: f32, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    if r.hovered() {
        ui.painter().rect_filled(rect, 0.0, p.hover);
    }
    let color = if on { p.accent } else { p.text };
    paint_icon(ui, icon, 20.0, pos2(rect.center().x, rect.top() + 20.0), color);
    let galley = ui.painter().layout(label.into(), FontId::proportional(12.0), color, w - 6.0);
    ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 34.0), galley, color);
    focus_ring(ui, &r);
    r.clicked()
}

pub fn switch(ui: &mut Ui, p: &Pal, on: &mut bool, enabled: bool, label: &str) {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, mut r) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
        if r.clicked() {
            *on = !*on;
            r.mark_changed();
        }
        r.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *on, label));
        let k = ui.ctx().animate_bool_responsive(r.id, *on);
        let (fill, knob) = if *on { (p.accent, p.bg) } else { (p.raised, p.text) };
        ui.painter().rect(rect, 12.0, fill, Stroke::new(1.0, if *on { p.accent } else { p.border }), StrokeKind::Inside);
        ui.painter().circle_filled(pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, k), rect.center().y), 8.0, knob);
        focus_ring(ui, &r);
    });
}

/// Joined buttons, one of them on. Returns the clicked one.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, p: &Pal, now: T, items: &[(T, String)]) -> Option<T> {
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, label) in items {
            let on = *v == now;
            let b = Button::new(RichText::new(label).color(if on { p.bg } else { p.text })).fill(if on { p.text } else { p.raised });
            let r = ui.add(b);
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
            if r.clicked() && !on {
                hit = Some(*v);
            }
        }
    });
    hit
}

pub const MODES: [(Mode, &str, Icon, &str); 3] = [
    (Mode::Off, "Kapalı", icons::OFF, "Bu bilgisayara gelmez, bulutta kalır."),
    (Mode::OnDemand, "Online", icons::CLOUD, "Gezgin'de görünür ama yer kaplamaz; açınca iner."),
    (Mode::On, "Lokal", icons::MONITOR, "Bu bilgisayarda da durur, internet olmadan açılır."),
];
pub const MODES_W: f32 = 96.0;

/// Kapalı / Online / Lokal for one folder, at the right end of its row.
pub fn mode_buttons(ui: &mut Ui, p: &Pal, row: Rect, id: egui::Id, now: Mode, lang: &str) -> Option<Mode> {
    let mut hit = None;
    let left = row.right() - MODES_W;
    for (i, (m, name, icon, what)) in MODES.into_iter().enumerate() {
        let rect = Rect::from_min_size(pos2(left + i as f32 * 32.0, row.center().y - 13.0), vec2(32.0, 26.0));
        let r = ui.interact(rect, id.with(i), Sense::click());
        let (on, name) = (m == now, crate::i18n::t(lang, name));
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
        let fill = match (on, m) {
            (true, Mode::Off) => p.border,
            (true, Mode::OnDemand) => p.accent,
            (true, Mode::On) => p.text,
            _ if r.hovered() => p.hover,
            _ => p.raised,
        };
        ui.painter().rect_filled(rect.shrink2(vec2(1.0, 0.0)), 4.0, fill);
        paint_icon(ui, icon, 15.0, rect.center(), if on { p.bg } else { p.muted });
        focus_ring(ui, &r);
        if r.on_hover_text(format!("{name}\n{}", crate::i18n::t(lang, what))).clicked() && !on {
            hit = Some(m);
        }
    }
    hit
}

pub fn bar(ui: &mut Ui, p: &Pal, part: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, p.line);
    let w = rect.width() * part.clamp(0.0, 1.0);
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(w, 4.0)), 2.0, p.text);
}

pub fn line(ui: &mut Ui, p: &Pal) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.line);
}

/// The big ring: `part` of it filled, starting at the top.
pub fn ring(ui: &Ui, rect: Rect, part: f32, track: Color32, fill: Color32) {
    let (c, r, w) = (rect.center(), rect.width() / 2.0 - 7.0, 11.0);
    let at = |k: f32| c + r * egui::Vec2::angled(k * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2);
    let arc = |to: f32| (0..=128).map(|i| at(to * i as f32 / 128.0)).collect::<Vec<_>>();
    ui.painter().add(egui::Shape::line(arc(1.0), Stroke::new(w, track)));
    let part = part.clamp(0.0, 1.0);
    if part > 0.0 {
        ui.painter().circle_filled(at(0.0), w / 2.0, fill);
        ui.painter().circle_filled(at(part), w / 2.0, fill);
        ui.painter().add(egui::Shape::line(arc(part), Stroke::new(w, fill)));
    }
}

pub fn logo(ui: &Ui, rect: Rect) {
    const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="6" fill="#0b4f8a"/><path d="M10 22h12a4.6 4.6 0 0 0 .6-9.1A7 7 0 0 0 9.2 11.7 5.2 5.2 0 0 0 10 22z" fill="#fff"/><circle cx="22.5" cy="21.5" r="3.2" fill="#ff9628"/></svg>"##;
    Image::from_bytes("bytes://logo.svg", SVG).fit_to_exact_size(rect.size()).paint_at(ui, rect);
}
