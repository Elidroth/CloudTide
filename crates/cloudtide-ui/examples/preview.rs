//! The interface on sample data: `cargo run -p cloudtide-ui --example preview`.
//! PREVIEW picks the page: home, activity, folders, account, settings, support, ask, wizard, apple;
//! add "wide", "light" or a language such as "en" after commas.
use cloudtide_ui::*;
use std::collections::BTreeMap;
use std::sync::{Mutex, mpsc};

struct Fake {
    cfg: Mutex<Config>,
    tx: mpsc::Sender<Event>,
}

fn asks() -> bool {
    std::env::var("PREVIEW").is_ok_and(|p| p.starts_with("ask"))
}

impl Backend for Fake {
    fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }
    fn save_config(&self, cfg: Config) -> R<()> {
        *self.cfg.lock().unwrap() = cfg;
        Ok(())
    }
    fn log(&self) -> Vec<LogEntry> {
        [
            "OneDrive: İndirildi: Belgeler/Sözleşme.pdf",
            "OneDrive: Gönderildi: Projeler/Web Sitesi/index.html",
            "OneDrive: HATA Yedekler/arşiv.zip: sunucu yanıt vermedi (503); sonraki eşitlemede yeniden denenecek",
            "iCloud: eşitleme bitti (3 indirildi, 1 gönderildi)",
            "iCloud: İndirildi: Belgeler/Fatura Aralık.pdf",
            "OneDrive: Gönderildi: Bütçe 2026 çok uzun bir dosya adı ile birlikte son sürüm.xlsx",
            "CloudTide başlatıldı",
        ]
        .map(|t| LogEntry { time: "31.12.2026 21:51:42".into(), text: t.into() })
        .into()
    }
    fn pause(&self) {}
    fn resume(&self) {}
    fn sync_now(&self) {}
    fn ask_delete(&self) -> BTreeMap<String, Vec<String>> {
        if !asks() {
            return BTreeMap::new();
        }
        [("onedrive".to_string(), (1..=10).map(|i| format!("Belgeler/Eski/Rapor {i}.docx")).collect())].into()
    }
    fn answer_delete(&self, _: &str, _: Vec<String>, _: &str) -> R<()> {
        Ok(())
    }
    fn sign_out(&self, k: &str) -> R<()> {
        self.cfg.lock().unwrap().account_mut(k).connected = false;
        Ok(())
    }
    fn open_folder(&self, _: &str) -> R<()> {
        Ok(())
    }
    fn open_support(&self, _: &str) -> R<()> {
        Ok(())
    }
    fn start(&self, r: Request) {
        let e = match r {
            Request::PickFolder => Event::Folder(Some(r"E:\Bulut".into())),
            Request::SignIn(_) => Event::SigninUrl("https://example.com".into()),
            Request::AppleSignIn { .. } => Event::AppleNeedsCode,
            Request::AppleCode(_) => Event::SignedIn("icloud", Ok(())),
            Request::Items(k, p) => {
                let l = if p.is_empty() {
                    vec![("Belgeler", true, true), ("Fotoğraflar", true, true), ("Müzik", false, true), ("Projeler", true, true), ("Yedekler", true, true), ("Bütçe 2026.xlsx", false, false), ("Notlar.txt", false, false), ("Sunum.pptx", false, false)]
                } else {
                    vec![("2025", true, true), ("2026", false, true)]
                };
                Event::Items(k, p, Ok(l.into_iter().map(|(n, h, d)| (n.to_string(), h, d)).collect()))
            }
            Request::Quota(k) => Event::Quota(k, Some(if k == "icloud" { (258_900_000_000, 1_979_120_000_000) } else { (612_360_000_000, 1_099_511_627_776) })),
            Request::CheckUpdate => Event::UpdateChecked(Ok(Some("0.3.0".into()))),
            Request::InstallUpdate => Event::InstallFailed("deneme".into()),
        };
        let _ = self.tx.send(e);
    }
    fn work_area(&self) -> Option<[f32; 4]> {
        None
    }
}

struct Shell(App);
impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.0.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

fn main() -> eframe::Result {
    let want = std::env::var("PREVIEW").unwrap_or_default();
    let has = |w: &str| want.split(',').any(|x| x == w);
    let page = want.split(',').next().unwrap_or_default().to_string();
    use Mode::*;
    let mut cfg = Config { setup_done: page != "wizard" && page != "empty", drive_root: r"D:\CloudTide".into(), lang: ["en", "de", "fr", "it", "pt"].into_iter().find(|l| has(l)).unwrap_or("tr").into(), ..Default::default() };
    if has("light") {
        cfg.theme = "light".into();
    }
    if page != "wizard" && page != "empty" {
        cfg.onedrive = Account { connected: true, local: r"D:\CloudTide\OneDrive".into(), folders: [("Belgeler", On), ("Fotoğraflar", OnDemand), ("Fotoğraflar/2026", On), ("Yedekler/2025", On), ("Notlar.txt", OnDemand)].map(|(k, v)| (k.to_string(), v)).into(), ..Default::default() };
        cfg.icloud = Account { connected: true, local: r"D:\CloudTide\iCloud Drive".into(), ..Default::default() };
        (cfg.schedule_on, cfg.up_kbps) = (page == "settings", 5120);
    }
    let size = if has("wide") { [1024.0, 768.0] } else { [400.0, 768.0] };
    let (tx, rx) = mpsc::channel();
    for i in 0..60u64 {
        let v = (3_000_000.0 + 1_400_000.0 * (i as f64 / 7.0).sin()) as u64;
        let s = (850_000 + i * 900, v);
        let _ = tx.send(Event::Tick(Tick {
            up: s.0,
            down: s.1,
            state: if has("paused") { State::Paused } else { State::Running },
            accounts: [("onedrive", s), ("onedrive_business", (0, 0)), ("icloud", (0, 0))].into(),
            working: if has("idle") { BTreeMap::new() } else { [("onedrive", "OneDrive: İndiriliyor: Fotoğraflar/2026/IMG_2041.jpg".to_string())].into() },
            progress: if has("idle") { BTreeMap::new() } else { [("onedrive", Progress { files: 412, bytes: 5_300_000_000, done_files: 128, done_bytes: 1_908_000_000 })].into() },
        }));
    }
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size(size).with_decorations(false), ..Default::default() };
    let wide = has("wide");
    eframe::run_native("CloudTide", options, Box::new(move |cc| {
        let b = Fake { cfg: Mutex::new(cfg), tx };
        let mut app = App::new(&cc.egui_ctx, Box::new(b), rx, "0.2.0-beta.202612312130");
        app.preview(&page, wide);
        Ok(Box::new(Shell(app)))
    }))
}
