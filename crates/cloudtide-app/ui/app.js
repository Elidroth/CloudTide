// CloudTide UI. Plain JS: views are rendered as HTML strings, clicks go
// through data-act / data-view, settings fields bind with data-cfg.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

let cfg = null;
let view = "overview";
let tab = "general";     // account page tab: general / folders / settings
let quota = {};          // account -> [used, total]
let folders = {};        // account -> root folder names; missing = not loaded
let foldersErr = {};     // account -> error text
let busy = "";           // what the sync is doing right now (from the tick)
const ACCOUNTS = { onedrive: "OneDrive", onedrive_business: "OneDrive İş", icloud: "iCloud Drive" };
const ACCOUNT_ICON = { onedrive: "cloud", onedrive_business: "briefcase", icloud: "apple" };
// Which account the sync is working on ("OneDrive İş: ..." / "OneDrive: ..." / "iCloud: ...").
let working = {};          // account -> what its sync is doing ("label: text"), from the tick
let progress = {};         // account -> files and bytes of its running pass, from the tick
// How the backend starts each account's log and status lines.
const LOG_PREFIX = { onedrive: "OneDrive: ", onedrive_business: "OneDrive İş: ", icloud: "iCloud: " };
const isAcct = (v) => v in ACCOUNTS;
// The account a folder list belongs to: the wizard's while it is open, else the page's.
const curAcct = () => ($("#overlay").classList.contains("show") ? W.acct : view);
let asks = {};            // account -> files deleted here, waiting for an answer
let ask = { acct: null, step: 0 };
let update = null;        // newer release found: { version, notes }
let version = "";         // this build's version
let state = "running";   // from the backend tick
const samples = [];      // last speed samples {up, down} per second, all accounts
const acctSamples = { onedrive: [], onedrive_business: [], icloud: [] };
window.samplesAll = samples; // the graph's source on the overview
const MAX_SAMPLES = 120;

const $ = (s) => document.querySelector(s);
// Folder names come from the cloud: always escape before putting into HTML.
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const ICON = {
  home: '<path d="M3 11l9-7 9 7"/><path d="M5 10v10h14V10"/><path d="M10 20v-6h4v6"/>',
  activity: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  file: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>',
  fileOn: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/><path d="M9 14l2 2 4-4"/>',
  folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/>',
  chevR: '<path d="M9 6l6 6-6 6"/>',
  chevsL: '<path d="M12 6l-6 6 6 6"/><path d="M18 6l-6 6 6 6"/>',
  chevsR: '<path d="M6 6l6 6-6 6"/><path d="M12 6l6 6-6 6"/>',
  folderOn: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/><path d="M9 13l2 2 4-4"/>',
  cloud: '<path d="M7 18h10a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.1 9.2 4.5 4.5 0 0 0 7 18z"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  sync: '<path d="M20 11a8 8 0 0 0-14.3-4.9L4 8"/><path d="M4 4v4h4"/><path d="M4 13a8 8 0 0 0 14.3 4.9L20 16"/><path d="M20 20v-4h-4"/>',
  pause: '<path d="M9 5v14M15 5v14"/>',
  trash: '<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13h10l1-13"/>',
  monitor: '<rect x="3" y="4" width="18" height="12" rx="1.5"/><path d="M8 20h8M12 16v4"/>',
  off: '<circle cx="12" cy="12" r="8"/><path d="M6.5 6.5l11 11"/>',
  download: '<path d="M12 4v11"/><path d="M7 10l5 5 5-5"/><path d="M5 20h14"/>',
  play: '<path d="M7 5l12 7-12 7z"/>',
  open: '<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M19 14v5H5V5h5"/>',
  logout: '<path d="M15 4h4v16h-4"/><path d="M10 8l-4 4 4 4"/><path d="M6 12h10"/>',
  speed: '<path d="M4 18a8 8 0 1 1 16 0"/><path d="M12 18l4-6"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  palette: '<circle cx="12" cy="12" r="9"/><circle cx="8" cy="10" r="1.2"/><circle cx="12" cy="7.5" r="1.2"/><circle cx="16" cy="10" r="1.2"/>',
  briefcase: '<rect x="3" y="7" width="18" height="13" rx="2"/><path d="M8 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><path d="M3 13h18"/>',
  check: '<circle cx="12" cy="12" r="9"/><path d="M8 12l3 3 5-6"/>',
  minimize: '<path d="M6 12h12"/>',
  maximize: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
  restore: '<rect x="5" y="8" width="11" height="11" rx="1.5"/><path d="M8 8V5h11v11h-3"/>',
  close: '<path d="M6 6l12 12M18 6L6 18"/>',
  star: '<path d="M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z"/>',
  bug: '<rect x="8" y="8" width="8" height="12" rx="4"/><path d="M9 8a3 3 0 0 1 6 0M4 12h4M16 12h4M5 7l3 2M19 7l-3 2M5 18l3-2M19 18l-3-2M12 12v8"/>',
  bulb: '<path d="M9 18h6M10 21h4"/><path d="M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z"/>',
  question: '<circle cx="12" cy="12" r="9"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14M12 17.5v.01"/>',
  coffee: '<path d="M4 9h12v5a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5z"/><path d="M16 10h1.5a2.5 2.5 0 0 1 0 5H16"/><path d="M8 3c-.6 1 .6 2 0 3M12 3c-.6 1 .6 2 0 3"/><path d="M3 21h14"/>',
  heart: '<path d="M12 20s-7-4.5-7-10a4 4 0 0 1 7-2.6A4 4 0 0 1 19 10c0 5.5-7 10-7 10z"/>',
  apple: '<path d="M16 3c-1.5.2-3 1.4-3 3 1.5 0 3-1.2 3-3z"/><path d="M12.5 8c-1-.5-2.5-1-4-.5C6 8.3 5 11 5.5 14c.5 3 2.5 6 4 6 1 0 1.5-.5 2.5-.5s1.5.5 2.5.5c1.5 0 3.5-3 4-6-2-.8-2.5-4-.5-5.5-1-1.2-2.5-1.5-3.5-1z"/>',
};
const ic = (n) => `<svg class="i" viewBox="0 0 24 24">${ICON[n]}</svg>`;

function fmtBytes(n) {
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return n.toLocaleString(LOCALE[lang()], { maximumFractionDigits: i ? 1 : 0 }) + " " + u[i];
}
const fmtSpeed = (n) => fmtBytes(n) + t("/sn");
const limitText = (k) => (k > 0 ? fmtSpeed(k * 1024) : t("sınırsız"));
const STATE_TEXT = { running: "Eşitleme açık", paused: "Duraklatıldı", schedule: "Eşitleme saatleri dışında" };

// Beta builds are 0.1.0-beta.<yyyyMMddHHmm>; shown as "0.1b · 20.12.2026 15:30".
function fmtVersion(v) {
  const m = /^(\d+)\.(\d+)\.\d+-beta\.(\d{4})(\d\d)(\d\d)(\d\d)(\d\d)$/.exec(v);
  return m ? `${m[1]}.${m[2]}b · ${m[5]}.${m[4]}.${m[3]} ${m[6]}:${m[7]}` : v;
}

// Status bar notice for a found update; a click installs it.
function showUpdate() {
  const el = $("#s-update");
  el.hidden = !update;
  if (update) el.textContent = t("Yeni sürüm {v} · Güncelle", { v: fmtVersion(update.version) });
}

// ---------- files deleted here: ask what to do ----------
async function loadAsks() {
  asks = await invoke("get_ask_delete");
  const n = Object.values(asks).reduce((a, l) => a + l.length, 0);
  const b = $("#s-ask");
  b.hidden = !n;
  b.textContent = t("{n} silinen dosya onay bekliyor", { n });
  return n;
}

function openAsk() {
  ask = { acct: Object.keys(asks).find((k) => asks[k].length), step: 0 };
  if (!ask.acct) return $("#ask").classList.remove("show");
  renderAsk();
  $("#ask").classList.add("show");
}

function renderAsk() {
  const files = asks[ask.acct], more = files.length - 8;
  const list = files.slice(0, 8).map((p) => `<div class="row file">${ic("file")}<span class="name">${esc(p)}</span></div>`).join("")
    + (more > 0 ? `<div class="note">${t("ve {n} dosya daha", { n: more })}</div>` : "");
  const choice = (v, icon, title, note) => `<button class="choice" data-act="ask-${v}">${ic(icon)}<span><div class="t">${title}</div><div class="note">${note}</div></span></button>`;
  const body = ask.step === 0
    ? choice("local", "monitor", t("Yalnızca bilgisayardan sil"), t("Bulutta kalır."))
      + choice("both", "trash", t("Her iki yerden sil"), t("{name} içinden de silinir; bulutun çöp kutusundan geri alınabilir.", { name: t(ACCOUNTS[ask.acct]) }))
    : choice("online", "cloud", t("Online kalsın"), t("Gezgin'de bulut simgesiyle görünür, yer kaplamaz; açınca iner."))
      + choice("off", "off", t("Eşitlemeden çıkar"), t("Bulutta kalır, bu bilgisayarda görünmez."));
  $("#ask-box").innerHTML = `<div class="head"><h1 style="font-size:19px">${t("Bu bilgisayardan silinen dosyalar")}</h1>
      <div class="sub">${t("{name} · {n} dosya. Seçiminize göre davranılacak.", { name: t(ACCOUNTS[ask.acct]), n: files.length })}</div></div>
    <div class="body"><div class="folders" style="margin-bottom:14px">${list}</div>${body}</div>
    <div class="foot">${ask.step ? `<button class="btn" data-act="ask-back">${t("Geri")}</button>` : "<span></span>"}<button class="btn" data-act="ask-later">${t("Sonra karar ver")}</button></div>`;
}

async function answerAsk(choice) {
  try {
    await invoke("answer_delete", { account: ask.acct, paths: asks[ask.acct], choice });
  } catch (e) { return toast(e); }
  if (choice !== "both") cfg = await invoke("get_config");
  await loadAsks();
  openAsk(); // the next account, if any
  if (choice !== "both") render();
}

function toast(msg) {
  const el = $("#toast");
  el.textContent = String(msg);
  clearTimeout(toast.t);
  toast.t = setTimeout(() => (el.textContent = ""), 7000);
}

function applyTheme() {
  document.documentElement.dataset.theme = cfg.theme;
  document.body.classList.toggle("icons-large", cfg.side_icons !== "small");
  document.documentElement.lang = lang();
  $(".side-label").textContent = t("HESAPLAR");
}

// redraw=false: the control already shows the new value, so redrawing the page would only make it flash.
async function save(redraw = true) {
  try {
    await invoke("save_config", { cfg });
  } catch (e) {
    toast(e);
    cfg = await invoke("get_config"); // put the page back to what is stored
    redraw = true;
  }
  applyTheme();
  if (redraw) render();
}

// ---------- sidebar ----------
function renderSide() {
  const label = { overview: [ic("home"), t("Ana ekran")], settings: [ic("gear"), t("Ayarlar")] };
  document.querySelectorAll(".side > .nav[data-view]").forEach((b) => {
    const [icon, text] = label[b.dataset.view];
    b.innerHTML = `${icon}<span class="lbl">${text}</span>`;
    b.title = text;
    b.classList.toggle("on", view === b.dataset.view);
  });
  $("#accounts").innerHTML = Object.entries(ACCOUNTS).map(([k, tr]) => {
    const name = t(tr), on = cfg[k].connected, q = quota[k];
    return `<button class="nav acct ${view === k ? "on" : ""}" data-view="${k}" title="${name}">
      <span class="name"><span class="aico ${on ? "on" : ""}">${ic(ACCOUNT_ICON[k])}</span><span class="lbl">${name}</span><span class="busy-mark" data-acct="${k}">${ic("sync")}</span></span>
      <span class="mini">${on && q ? `<span class="bar"><i style="width:${(q[0] / q[1]) * 100}%"></i></span>${fmtBytes(q[0])} / ${fmtBytes(q[1])}` : on ? t("bağlı") : t("bağlı değil")}</span>
    </button>`;
  }).join("");
  $("#add-account").innerHTML = ic("plus") + `<span class="lbl">${t("Hesap ekle")}</span>`;
  $("#add-account").title = t("Hesap ekle");
  $("#support").innerHTML = ic("coffee") + `<span class="lbl">${t("Destek ol")}</span>`;
  $("#support").title = t("Destek ol");
  const mini = document.body.classList.contains("side-mini");
  $("#side-toggle").innerHTML = ic(mini ? "chevsR" : "chevsL");
  $("#side-toggle").title = t(mini ? "Menüyü genişlet" : "Menüyü daralt");
  movePill();
  winButtons();
}

// ---------- window frame ----------
const win = window.__TAURI__.window?.getCurrentWindow?.();
async function winButtons() {
  const max = win ? await win.isMaximized().catch(() => false) : false;
  for (const [k, n, tip] of [["minimize", "minimize", "Simge durumuna küçült"], ["maximize", max ? "restore" : "maximize", max ? "Önceki boyut" : "Ekranı kapla"], ["close", "close", "Tepsiye gizle"]]) {
    const b = $(`[data-win="${k}"]`);
    b.innerHTML = ic(n);
    b.setAttribute("aria-label", t(tip));
    b.dataset.tip = esc(t(tip));
  }
}
document.addEventListener("click", (e) => {
  const b = e.target.closest("[data-win]");
  if (!b || !win) return;
  if (b.dataset.win === "minimize") win.minimize();
  else if (b.dataset.win === "maximize") win.toggleMaximize();
  else win.close(); // the app turns this into "hide to tray"
});
// Bottom tabs (Ayarlar) move when the window is resized: keep the highlight on them.
window.addEventListener("resize", () => { winButtons(); pillAt = null; movePill(); });

// One tooltip for every [data-tip], shown after a short rest of the mouse.
let tipTimer = null;
document.addEventListener("mouseover", (e) => {
  const el = e.target.closest("[data-tip]"), tip = $("#tip");
  clearTimeout(tipTimer);
  tip.classList.remove("show");
  if (!el) return;
  tipTimer = setTimeout(() => {
    tip.innerHTML = el.dataset.tip;
    const r = el.getBoundingClientRect(), w = tip.offsetWidth, h = tip.offsetHeight;
    const below = r.bottom + 6 + h < innerHeight;
    tip.style.left = Math.max(6, Math.min(innerWidth - w - 6, r.left + r.width / 2 - w / 2)) + "px";
    tip.style.top = (below ? r.bottom + 6 : r.top - h - 6) + "px";
    tip.classList.add("show");
  }, 450);
});
document.addEventListener("mousedown", () => { clearTimeout(tipTimer); $("#tip").classList.remove("show"); });

// The page-coloured piece behind the selected tab; it slides between tabs.
let pillAt = null;
function movePill() {
  const pill = $("#side-pill"), b = $(".side .nav.on");
  if (!b) return pill.classList.remove("show");
  pill.classList.toggle("still", pillAt === null); // first time: appear in place
  pill.style.top = b.offsetTop + "px";
  pill.style.height = b.offsetHeight + "px";
  pill.classList.add("show");
  pillAt = view;
  requestAnimationFrame(() => pill.classList.remove("still"));
}

// ---------- views ----------
function acctCard(k) {
  const a = cfg[k], q = quota[k];
  const on = Object.values(a.folders).filter((m) => m !== "off").length;
  return `<div class="card"><h2>${ic(ACCOUNT_ICON[k])}${t(ACCOUNTS[k])}<span class="busy-mark" data-acct="${k}">${ic("sync")}</span></h2>
    ${a.connected ? `<div class="d note">${esc(a.local)}</div>
      ${q ? `<div class="bar big"><i style="width:${(q[0] / q[1]) * 100}%"></i></div><div class="note">${t("{used} / {total} kullanılıyor", { used: fmtBytes(q[0]), total: fmtBytes(q[1]) })}</div>` : ""}
      <div class="note">${t("{n} klasör eşitlemede", { n: on })}</div>`
    : `<div class="note">${t("Bağlı değil.")}</div><button class="btn" data-act="wizard" data-acct="${k}">${t("Hesap ekle")}</button>`}
  </div>`;
}

function overview() {
  return `
    <h1>${t("Ana ekran")}</h1><div class="sub">${t("Tüm hesapların eşitleme durumu")}</div>
    ${statusCard()}
    ${speedCard(t("Sınır: ↑ {up} · ↓ {down}", { up: limitText(cfg.up_kbps), down: limitText(cfg.down_kbps) }))}
    <div class="grid3">
      ${Object.keys(ACCOUNTS).map(acctCard).join("")}
    </div>
    ${activityCard()}`;
}

function statusCard() {
  return `<div class="card"><div class="row">
      <span class="st-icon" id="st-icon"></span>
      <div class="txt"><div class="t" id="st-title"></div><div class="d" id="st-desc"></div></div>
      <div class="ctrl"><button class="btn" data-act="sync-now">${ic("sync")}${t("Şimdi eşitle")}</button><button class="btn" id="st-btn" data-act="toggle-pause"></button></div>
    </div>
    <div class="st-prog" id="st-prog" hidden>
      <div class="bar big"><i id="st-bar"></i></div>
      <div class="st-prog-t"><span id="st-done"></span><span id="st-left"></span><span id="st-eta"></span></div>
    </div></div>`;
}

function speedCard(limits) {
  return `<div class="card">
      <h2>${ic("speed")}${t("Bağlantı hızı")}</h2>
      <div class="legend">
        <span><b style="background:var(--orange)"></b>${t("Gönderme")} <span id="sp-up">0 B/sn</span></span>
        <span><b style="background:var(--accent)"></b>${t("Alma")} <span id="sp-down">0 B/sn</span></span>
        <span>${limits}</span>
      </div>
      <canvas id="graph"></canvas>
    </div>`;
}

function activityCard() {
  return `<details class="card" id="act" ${actOpen ? "open" : ""}>
      <summary>${ic("activity")}${t("Etkinlik")} <span class="note" id="act-count"></span><svg class="i chev" viewBox="0 0 24 24"><path d="M6 9l6 6 6-6"/></svg></summary>
      <div class="log" id="log"></div>
    </details>`;
}

let actOpen = localStorage.getItem("actOpen") === "1";
async function loadLog() {
  const box = $("#log");
  if (!box) return;
  let log = await invoke("get_log");
  const pre = isAcct(view) ? LOG_PREFIX[view] : null;
  if (pre) log = log.filter((l) => l.text.startsWith(pre)).map((l) => ({ ...l, text: l.text.slice(pre.length) }));
  $("#act-count").textContent = `(${log.length})`;
  if (!actOpen) return;
  box.innerHTML = log.length
    ? log.map((l) => `<div class="row"><span class="time">${esc(l.time)}</span><span>${esc(te(l.text))}</span></div>`).join("")
    : `<div class="empty">${t("Henüz bir şey yok.")}</div>`;
}
document.addEventListener("toggle", (e) => {
  if (e.target.id !== "act") return;
  actOpen = e.target.open;
  localStorage.setItem("actOpen", actOpen ? "1" : "0");
  loadLog();
}, true);

const sw = (key, off) => `<label class="switch"><input type="checkbox" data-cfg="${key}" ${cfg[key] ? "checked" : ""} ${off ? "disabled" : ""}><span></span></label>`;
const row = (title, d, ctrl) => `<div class="row"><div class="txt"><div class="t">${title}</div><div class="d">${d}</div></div>${ctrl}</div>`;

function settings() {
  const opt = (v) => `<option value="${v}" ${cfg.interval_min === v ? "selected" : ""}>${t("{n} dk", { n: v })}</option>`;
  const pick = (k, v, text, def = "large") => `<button class="${(cfg[k] || def) === v ? "on" : ""}" data-act="pick" data-k="${k}" data-v="${v}">${text}</button>`;
  const theme = (v, text) => `<button class="${cfg.theme === v ? "on" : ""}" data-act="theme" data-v="${v}">${text}</button>`;
  return `<h1>${t("Ayarlar")}</h1><div class="sub">${t("Tüm hesaplar için eşitleme, hız, zamanlama ve görünüm.")}</div>
    <div class="card"><h2>${ic("sync")}${t("Eşitleme")}</h2>
      ${row(t("Eşitleme aralığı"), t("CloudTide'in her hesapta değişiklikleri ne sıklıkla denetlediği."), `<select data-cfg="interval_min">${[5, 10, 15, 30, 60].map(opt).join("")}</select>`)}
      ${row(t("Oturum açılınca başlat"), t("CloudTide, bu bilgisayarda oturum açtığınızda başlar; dosyalarınız eşitlenmiş kalır."), sw("start_at_login"))}
      ${row(t("Simge durumunda başlat"), t("Windows ile başladığında pencere açılmaz; CloudTide tepside çalışır."), sw("start_minimized", !cfg.start_at_login))}
    </div>
    <div class="card"><h2>${ic("speed")}${t("Toplam hız sınırı")}</h2>
      <div class="note">${t("Tüm hesaplar birlikte. Her hesabın kendi sınırı, hesabın Ayarlar sekmesindedir.")}</div>
      ${row(t("Gönderme sınırı"), t("Değişiklik süren aktarıma hemen uygulanır."), limitCtrl("up"))}
      ${row(t("Alma sınırı"), t("İndirmeler için."), limitCtrl("down"))}
    </div>
    <div class="card"><h2>${ic("clock")}${t("Zamanlama")}</h2>
      ${row(t("Yalnızca belirli saatlerde eşitle"), t("Saat dışında aktarımlar duraklar, saat gelince kaldığı yerden sürer."), sw("schedule_on"))}
      <div class="presets">
        ${Object.keys(SCHEDULES).map((k) => `<button class="btn" data-act="sch-preset" data-v="${k}" ${cfg.schedule_on ? "" : "disabled"}>${t(k)}</button>`).join("")}
        <span class="note" style="margin-left:auto;align-self:center">${weekSummary()}</span>
      </div>
      ${weekGrid()}
      <div class="note" style="margin-top:6px">${t("Dolu saatlerde eşitleme serbest. Sürükleyerek boyayın; gün veya saat başlığına tıklayınca tüm satır / sütun değişir. Turuncu çerçeve şu anki saat.")}</div>
    </div>
    <div class="card"><h2>${ic("palette")}${t("Görünüm")}</h2>
      ${row(t("Dil"), t("Uygulamanın dili."), `<select data-lang>${LANGS.map(([v, n]) => `<option value="${v}" ${lang() === v ? "selected" : ""}>${n}</option>`).join("")}</select>`)}
      ${row(t("Tema"), t("Dark Fusion varsayılan koyu temadır."), `<div class="seg">${theme("fusion", "Dark Fusion")}${theme("light", t("Açık"))}${theme("black", t("Siyah"))}</div>`)}
      ${row(t("Menü simgeleri"), t("Sol menüdeki simgelerin boyutu."), `<div class="seg">${pick("side_icons", "large", t("Büyük"))}${pick("side_icons", "small", t("Küçük"))}</div>`)}
    </div>
    <div class="card"><h2>${ic("download")}${t("Güncellemeler")}</h2>
      ${row(t("Otomatik denetle"), t("Günde bir kez yeni sürüm olup olmadığına bakar; kurmadan önce sorar."), sw("auto_update"))}
      ${row(t("Sürüm {v}", { v: version }), update ? t("Yeni sürüm hazır: {v}", { v: fmtVersion(update.version) }) : t("Yeni sürümler GitHub'dan imzalı olarak indirilir."),
        update ? `<button class="btn primary" data-act="update-install">${t("Güncelle ve yeniden başlat")}</button>` : `<button class="btn" data-act="update-check">${t("Güncellemeleri denetle")}</button>`)}
    </div>
    <div class="note">CloudTide ${version} · ${t("Ayar dosyası: {path}", { path: "%APPDATA%\\CloudTide\\config.json" })}</div>`;
}

// ---------- speed limit picker ----------
const PRESETS = { mb: [1, 2, 4, 6, 8, 10, 15, 20, 30, 50], kb: [50, 100, 150, 200, 300, 400, 500, 600, 800, 900] };
const manualOpen = {}; // "account|dir" -> the manual field is shown

// `k` = an account key for that account's own limit; none = the overall limit.
function limitCtrl(dir, k = "") {
  const o = k ? cfg[k] : cfg;
  const kbps = o[dir + "_kbps"], unit = o[dir + "_unit"] || "mb", div = unit === "mb" ? 1024 : 1;
  const val = kbps / div, U = unit === "mb" ? "MB" : "KB";
  const manual = manualOpen[k + "|" + dir] || (kbps > 0 && !PRESETS[unit].includes(val));
  const sel = manual ? "manual" : String(kbps ? val : 0);
  const opt = (v, t) => `<option value="${v}" ${sel === String(v) ? "selected" : ""}>${t}</option>`;
  const unitBtn = (v) => `<button class="${unit === v ? "on" : ""}" data-act="unit" data-dir="${dir}" data-acct="${k}" data-v="${v}">${v.toUpperCase()}</button>`;
  return `<div class="ctrl">
    <select data-limit="${dir}" data-acct="${k}">${opt(0, t("Sınırsız"))}${PRESETS[unit].map((v) => opt(v, `${v} ${U}${t("/sn")}`)).join("")}${opt("manual", t("Manuel…"))}</select>
    ${manual ? `<input type="number" min="1" step="any" data-limit-manual="${dir}" data-acct="${k}" value="${kbps ? +val.toFixed(2) : ""}" placeholder="${U}${t("/sn")}">` : ""}
    <span class="seg">${unitBtn("kb")}${unitBtn("mb")}</span></div>`;
}

// ---------- weekly schedule ----------
const days = () => DAY_NAMES[lang()];
const ALL = (1 << 24) - 1;
const hours = (from, to) => { let m = 0; for (let h = from; h !== to; h = (h + 1) % 24) m |= 1 << h; return m; };
const SCHEDULES = {
  "Her zaman": () => Array(7).fill(ALL),
  "Geceleri (22–07)": () => Array(7).fill(hours(22, 7)),
  "Mesai dışında": () => [...Array(5).fill(hours(18, 8)), ALL, ALL],
  "Yalnızca hafta sonu": () => [0, 0, 0, 0, 0, ALL, ALL],
};
const isOn = (d, h) => ((cfg.schedule[d] >>> h) & 1) === 1;

function weekSummary() {
  const n = cfg.schedule.reduce((s, m) => s + m.toString(2).split("1").length - 1, 0);
  return t("Haftada {n} / 168 saat serbest", { n });
}

function weekGrid() {
  const now = new Date(), wd = (now.getDay() + 6) % 7, hr = now.getHours();
  let html = "<div></div>";
  for (let h = 0; h < 24; h++) html += `<div class="h" data-act="sch-hour" data-h="${h}">${h % 3 === 0 ? String(h).padStart(2, "0") : ""}</div>`;
  days().forEach((name, d) => {
    html += `<div class="day" data-act="sch-day" data-d="${d}">${name}</div>`;
    for (let h = 0; h < 24; h++) html += `<div class="c ${isOn(d, h) ? "on" : ""} ${d === wd && h === hr ? "now" : ""}" data-d="${d}" data-h="${h}" title="${name} ${String(h).padStart(2, "0")}:00–${String(h + 1).padStart(2, "0")}:00"></div>`;
  });
  return `<div class="week ${cfg.schedule_on ? "" : "off"}">${html}</div>`;
}

// Next hour (from now) when syncing is allowed again, as text.
function nextAllowed() {
  const t = new Date();
  for (let i = 1; i <= 168; i++) {
    const n = new Date(t.getTime() + i * 3600e3);
    if (isOn((n.getDay() + 6) % 7, n.getHours())) return `${days()[(n.getDay() + 6) % 7]} ${String(n.getHours()).padStart(2, "0")}:00`;
  }
  return t("hiç (tablo boş)");
}

let paint = null; // value being painted while the mouse is down
document.addEventListener("mousedown", (e) => {
  const c = e.target.closest(".week .c");
  if (!c) return;
  paint = !c.classList.contains("on");
  setCell(c);
});
document.addEventListener("mouseover", (e) => {
  const c = e.target.closest(".week .c");
  if (c && paint !== null && e.buttons === 1) setCell(c);
});
document.addEventListener("mouseup", () => { if (paint !== null) { paint = null; save(); } });
function setCell(c) {
  const d = +c.dataset.d, h = +c.dataset.h;
  cfg.schedule[d] = paint ? cfg.schedule[d] | (1 << h) : cfg.schedule[d] & ~(1 << h);
  c.classList.toggle("on", paint);
}

// Folder tree. A setting covers the folder and everything below it unless
// a subfolder has its own; the sync engine reads the rules the same way.
const subs = {};          // "account|path" -> [[name, hasChildren]] | "loading" | {err}
const expanded = new Set(); // "account|path"
const parentOf = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : null);
function effMode(modes, p) {
  for (let q = p; q !== null; q = parentOf(q)) if (modes[q]) return modes[q];
  return "off";
}

// [value, name, icon, what it does]; text goes through t()
const MODES = [
  ["off", "Kapalı", "off", "Bu bilgisayara gelmez, bulutta kalır."],
  ["ondemand", "Online", "cloud", "Gezgin'de görünür ama yer kaplamaz; açınca iner."],
  ["on", "Lokal", "monitor", "Bu bilgisayarda da durur, internet olmadan açılır."],
];
const picked = new Set(); // "account|file name" selected; a setting on one goes to all
let pickAnchor = null;     // last plainly clicked file, the start of a Shift range
const isFileRule = (k, p) => !p.includes("/") && (folders[k] || []).some(([n, , d]) => n === p && !d);

function folderRows(k, modes) {
  const seg = (p, m) => `<span class="seg">${MODES.map(([v, l, i, d]) => `<button class="${m === v ? "on" : ""}" data-act="mode" data-p="${esc(p)}" data-v="${v}" aria-label="${t(l)}" data-tip="<b>${t(l)}</b>${esc(t(d))}">${ic(i)}</button>`).join("")}</span>`;
  const arrow = (p, has) => {
    const open = expanded.has(k + "|" + p);
    return has ? `<button class="tw ${open ? "open" : ""}" data-act="expand" data-p="${esc(p)}" aria-label="${t(open ? "Daralt" : "Genişlet")}" aria-expanded="${open}">${ic("chevR")}</button>` : '<span class="tw"></span>';
  };
  const icon = (m, dir) => ic(m === "on" ? (dir ? "folderOn" : "fileOn") : m === "ondemand" ? "cloud" : dir ? "folder" : "file");
  const row = (p, name, has, depth) => {
    const m = effMode(modes, p);
    const partly = m === "off" && Object.keys(modes).some((q) => q.startsWith(p + "/") && modes[q] !== "off");
    let out = `<div class="row" style="padding-left:${8 + depth * 20}px">${arrow(p, has)}<span class="name ${m === "on" ? "on-mark" : ""}">${icon(m, true)}${esc(name)}${partly ? `<span class="tag">${t("kısmen")}</span>` : ""}</span>${seg(p, m)}</div>`;
    if (expanded.has(k + "|" + p)) {
      const kids = subs[k + "|" + p], pad = `style="padding-left:${48 + depth * 20}px"`;
      if (kids === "loading" || kids === undefined) out += `<div class="row note" ${pad}>${t("Yükleniyor…")}</div>`;
      else if (kids.err) out += `<div class="row err" ${pad}>${esc(kids.err)}</div>`;
      else if (!kids.some((c) => c[2])) out += `<div class="row note" ${pad}>${t("Alt klasör yok")}</div>`;
      else out += kids.filter((c) => c[2]).map(([n, h]) => row(p + "/" + n, n, h, depth + 1)).join("");
    }
    return out;
  };
  // The files in the root: one setting for all, or each its own; tick several to set them at once.
  const all = folders[k], files = all.filter((c) => !c[2]), rootMode = modes[""] || "off";
  const own = files.filter(([n]) => modes[n] && modes[n] !== rootMode).length;
  let out = `<div class="row">${arrow("", files.length > 0)}<span class="name ${rootMode === "on" ? "on-mark" : ""}">${icon(rootMode, false)}${t("Kök klasördeki dosyalar")} <span class="note">(${files.length})</span>${own ? `<span class="tag">${t("{n} ayrı ayarlı", { n: own })}</span>` : ""}</span>${seg("", rootMode)}</div>`;
  if (expanded.has(k + "|") && files.length) {
    const ticked = files.filter(([n]) => picked.has(k + "|" + n)).length;
    out += `<div class="row bulk" style="padding-left:32px"><span class="note">${ticked ? t("{n} dosya seçili", { n: ticked }) + " · " : ""}${t("Shift ile aralık, Ctrl ile tek tek seçin; seçili bir dosyanın ayarını değiştirmek hepsini değiştirir.")}</span>
      <button class="btn" data-act="pick-all">${t(ticked === files.length ? "Seçimi temizle" : "Tümünü seç")}</button></div>`;
    out += files.map(([n]) => {
      const m = modes[n] || rootMode;
      return `<div class="row file ${picked.has(k + "|" + n) ? "sel" : ""}" data-file="${esc(n)}" style="padding-left:32px"><span class="name ${m === "on" ? "on-mark" : ""}">${icon(m, false)}${esc(n)}</span>${seg(n, m)}</div>`;
    }).join("");
  }
  return out + all.filter((c) => c[2]).map(([n, h]) => row(n, n, h, 0)).join("");
}

function clearSubs(k) {
  for (const key of Object.keys(subs)) if (key.startsWith(k + "|")) delete subs[key];
  for (const key of [...expanded]) if (key.startsWith(k + "|")) expanded.delete(key);
}

// Re-renders the page or wizard after a tree change, keeping the scroll place.
function rerenderFolders() {
  const box = $(".dialog .body"), top = box ? box.scrollTop : 0;
  if ($("#overlay").classList.contains("show")) { renderWizard(); if ($(".dialog .body")) $(".dialog .body").scrollTop = top; }
  else render();
}

async function loadSub(k, p) {
  subs[k + "|" + p] = "loading";
  try { subs[k + "|" + p] = await invoke("onedrive_folders", { account: k, path: p }); }
  catch (e) { subs[k + "|" + p] = { err: String(e) }; }
  rerenderFolders();
}

function acctView() {
  const k = view, name = t(ACCOUNTS[k]), a = cfg[k], q = quota[k];
  if (!a.connected) {
    const d = {
      onedrive: t("Kişisel Microsoft hesabınızla oturum açın; CloudTide klasörlerinizi listeler."),
      onedrive_business: t("İş veya okul hesabınızla oturum açın. Şirketiniz uygulama onayını kısıtladıysa BT yöneticinizin onayı gerekebilir."),
      icloud: t("Apple ID'nizle oturum açın; Apple güvenilir aygıtlarınıza bir doğrulama kodu gönderir."),
    }[k];
    return `<h1>${name}</h1><div class="sub">${t("Bağlı değil")}</div>
      <div class="card">${row(t("Oturum aç"), d, `<button class="btn primary" data-act="signin">${t("Oturum aç")}</button>`)}</div>`;
  }
  const tb = (v, icon, text) => `<button class="${tab === v ? "on" : ""}" data-act="tab" data-v="${v}">${ic(icon)}${t(text)}</button>`;
  const tabs = `<div class="seg tabs">${tb("general", "activity", "Genel")}${tb("folders", "folder", "Klasörler")}${tb("settings", "gear", "Ayarlar")}</div>`;
  let body;
  if (tab === "folders") {
    if (!folders[k] && !foldersErr[k]) loadFolders(k);
    body = foldersErr[k]
      ? `<div class="card"><div class="err">${esc(foldersErr[k])}</div><button class="btn" data-act="reload-folders">${t("Yeniden dene")}</button></div>`
      : !folders[k]
        ? `<div class="card empty">${t("Klasörler yükleniyor…")}</div>`
        : `<div class="card folders">${folderRows(k, a.folders)}</div>
           <div class="note">${t("Online: dosyalar Gezgin'de görünür ama yer kaplamaz, açınca iner (CloudTide tepside açık olmalı). Lokal: her şey bu bilgisayarda da durur.")}</div>`;
  } else if (tab === "settings") {
    body = `
      <div class="card"><h2>${ic("cloud")}${t("Depolama")}</h2>
        ${q ? `<div class="note">${name}: ${t("{used} / {total} kullanılıyor", { used: fmtBytes(q[0]), total: fmtBytes(q[1]) })}</div><div class="bar big"><i style="width:${(q[0] / q[1]) * 100}%"></i></div>` : `<div class="note">${t("Yükleniyor…")}</div>`}
      </div>
      <div class="card"><h2>${ic("folder")}${t("Bu bilgisayardaki klasör")}</h2>
        <div class="row"><div class="txt"><div class="t">${t("Konum")}</div><div class="d">${t("Klasörü değiştirirseniz sonraki eşitleme yeni klasörü doldurur. Eski klasör olduğu gibi kalır.")}</div><code class="path">${esc(a.local)}</code></div>
          <button class="btn orange" data-act="open-local">${ic("open")}${t("Aç")}</button><button class="btn" data-act="change-local">${t("Değiştir…")}</button></div>
      </div>
      <div class="card"><h2>${ic("speed")}${t("Hız sınırı")}</h2>
        ${row(t("Gönderme sınırı"), t("Yalnızca bu hesap için; Ayarlar'daki toplam sınır da geçerlidir."), limitCtrl("up", k))}
        ${row(t("Alma sınırı"), t("Yalnızca bu hesap için."), limitCtrl("down", k))}
      </div>
      <div class="card"><h2>${ic("user")}${t("Hesap")}</h2>
        ${row(t("Yeniden oturum aç"), t("CloudTide bu hesaba bağlanamadığında kullanın, örneğin parolanızı değiştirdikten sonra."), `<button class="btn" data-act="relogin">${t("Yeniden oturum aç")}</button>`)}
        ${row(t("Oturumu kapat"), t("CloudTide bu hesabı eşitlemeyi bırakır. Bu bilgisayardaki klasöre dokunulmaz."), `<button class="btn danger" data-act="signout">${ic("logout")}${t("Oturumu kapat…")}</button>`)}
      </div>`;
  } else {
    body = `${statusCard()}${speedCard(t("Bu hesap: ↑ {up} · ↓ {down}", { up: limitText(a.up_kbps), down: limitText(a.down_kbps) }))}${activityCard()}`;
  }
  return `<h1>${name}</h1><div class="sub">${name} · ${esc(a.local)}</div>${tabs}${body}`;
}

let shown = "";
async function render() {
  renderSide();
  const views = { overview, settings, onedrive: acctView, onedrive_business: acctView, icloud: acctView };
  const main = $("#main"), now = view + "|" + tab;
  main.innerHTML = await views[view]();
  // Fade the page in only when the user goes somewhere new, not on refreshes.
  if (now !== shown) { main.classList.remove("enter"); void main.offsetWidth; main.classList.add("enter"); main.scrollTop = 0; }
  shown = now;
  updateLive();
  if ($("#log")) loadLog();
}

// ---------- live parts (tick) ----------
function updateLive() {
  const running = state === "running";
  $("#s-state").textContent = busy && running ? te(busy) : t(STATE_TEXT[state]);
  document.body.classList.toggle("syncing", running && Object.keys(working).length > 0);
  document.querySelectorAll(".busy-mark").forEach((m) => m.classList.toggle("show", running && !!working[m.dataset.acct]));
  const all = samples[samples.length - 1] || { up: 0, down: 0 };
  $("#s-up").textContent = "↑ " + fmtSpeed(all.up);
  $("#s-down").textContent = "↓ " + fmtSpeed(all.down);
  if (!$("#st-title")) return;
  // The overview speaks for every account; an account page for itself.
  const acct = isAcct(view) ? view : null;
  const doing = !running ? "" : acct ? (working[acct] || "").slice(LOG_PREFIX[acct].length) : busy;
  $("#st-title").textContent = t("Durum: {s}", { s: t(doing ? "Eşitleniyor" : STATE_TEXT[state]) });
  const icon = doing ? "sync" : running ? "check" : "pause";
  $("#st-icon").className = "st-icon " + icon;
  $("#st-icon").innerHTML = ic(icon);
  $("#st-desc").textContent = state === "schedule"
    ? t("Bu saat eşitleme tablosunda kapalı. Sonraki başlangıç: {t}.", { t: nextAllowed() })
    : state === "paused" ? t(acct ? "Bu hesapta veri gönderilmiyor veya alınmıyor." : "Hiçbir hesapta veri gönderilmiyor veya alınmıyor.")
    : te(doing) || t("Her şey eşitlendi. Değişiklikler aralıklarla denetleniyor.");
  if (++updateLive.n % 3 === 0) loadLog();
  $("#st-btn").innerHTML = running ? ic("pause") + t("Tümünü duraklat") : ic("play") + t("Sürdür");
  const data = acct ? acctSamples[acct] : samples;
  showProgress(acct ? progress[acct] : Object.values(progress).reduce((a, p) => ({
    files: a.files + p.files, bytes: a.bytes + p.bytes, done_files: a.done_files + p.done_files, done_bytes: a.done_bytes + p.done_bytes,
  }), { files: 0, bytes: 0, done_files: 0, done_bytes: 0 }), data);
  const last = data[data.length - 1] || { up: 0, down: 0 };
  $("#sp-up").textContent = fmtSpeed(last.up);
  $("#sp-down").textContent = fmtSpeed(last.down);
}

updateLive.n = 0;

// Files and bytes of the running pass, and when it should finish at the recent speed.
function showProgress(p, data) {
  const box = $("#st-prog");
  box.hidden = !p || !p.files || p.done_files >= p.files;
  if (box.hidden) return;
  const num = (n) => n.toLocaleString(LOCALE[lang()]);
  $("#st-bar").style.width = (p.bytes ? (p.done_bytes / p.bytes) * 100 : (p.done_files / p.files) * 100) + "%";
  $("#st-done").textContent = t("{d} / {n} dosya · {db} / {nb}", { d: num(p.done_files), n: num(p.files), db: fmtBytes(p.done_bytes), nb: fmtBytes(p.bytes) });
  const leftBytes = Math.max(0, p.bytes - p.done_bytes);
  $("#st-left").textContent = t("Kalan: {n} dosya, {b}", { n: num(p.files - p.done_files), b: fmtBytes(leftBytes) });
  // The last 30 s smooth out the gaps between files; finished files only, so it errs a little late.
  const recent = data.slice(-30);
  const speed = recent.reduce((a, s) => a + s.up + s.down, 0) / Math.max(1, recent.length);
  let eta;
  if (state !== "running") eta = t("Tahmini bitiş: duraklatıldı");
  else if (speed < 1024) eta = t("Tahmini bitiş: hesaplanıyor…");
  else {
    const sec = leftBytes / speed, end = new Date(Date.now() + sec * 1000);
    const m = Math.round(sec / 60), d = Math.floor(m / 1440), h = Math.floor((m % 1440) / 60), mm = m % 60;
    const span = m < 1 ? t("1 dk'dan az") : [d && t("{n} gün", { n: d }), h && t("{n} sa", { n: h }), (!d && mm) && t("{n} dk", { n: mm })].filter(Boolean).join(" ");
    const clock = end.toLocaleTimeString(LOCALE[lang()], { hour: "2-digit", minute: "2-digit" });
    const day = end.toDateString() === new Date().toDateString() ? "" : end.toLocaleDateString(LOCALE[lang()], { day: "numeric", month: "short" }) + " ";
    eta = t("Tahmini bitiş: ~{span} ({at})", { span, at: day + clock });
  }
  $("#st-eta").textContent = eta;
}

// The backend sends one sample a second; the graph is redrawn every frame
// and slides between samples, so it moves smoothly instead of jumping.
let lastSampleAt = performance.now();
let shownMax = 16 * 1024;

function drawGraph(now) {
  const c = $("#graph");
  if (!c) return;
  const samples = isAcct(view) ? acctSamples[view] : window.samplesAll;
  const dpr = window.devicePixelRatio || 1;
  const w = c.clientWidth, h = c.clientHeight;
  if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr); }
  const g = c.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, h);
  const css = getComputedStyle(document.documentElement);
  const col = (v) => css.getPropertyValue(v).trim();
  // The scale eases towards its target instead of snapping.
  const target = Math.max(16 * 1024, ...samples.map((s) => Math.max(s.up, s.down))) * 1.15;
  shownMax += (target - shownMax) * 0.08;
  const max = shownMax;
  const left = 70, bottom = h - 18;
  g.font = "11px Segoe UI"; g.fillStyle = col("--muted"); g.strokeStyle = col("--line"); g.lineWidth = 1;
  for (let k = 0; k <= 4; k++) {
    const y = Math.round(6 + ((bottom - 6) * k) / 4) + 0.5;
    g.beginPath(); g.moveTo(left, y); g.lineTo(w, y); g.stroke();
    g.fillText(fmtSpeed((max * (4 - k)) / 4), 0, y + 4);
  }
  g.fillText(t("2 dk önce"), left, h - 2);
  g.textAlign = "right"; g.fillText(t("şimdi"), w, h - 2); g.textAlign = "left";
  if (!samples.length) return;
  const frac = Math.min((now - lastSampleAt) / 1000, 1); // how far into the current second
  const step = (w - left) / (MAX_SAMPLES - 1);
  const x = (i) => w - (samples.length - 1 - i + frac) * step;
  const y = (v) => bottom - ((bottom - 6) * v) / max;
  g.save();
  g.beginPath(); g.rect(left, 0, w - left, h); g.clip();
  for (const [key, color] of [["down", col("--accent")], ["up", col("--orange")]]) {
    const pts = samples.map((s, i) => [x(i), y(s[key])]);
    pts.push([w, pts[pts.length - 1][1]]); // the newest value runs to the right edge
    g.beginPath();
    g.moveTo(pts[0][0], pts[0][1]);
    for (let i = 1; i < pts.length; i++) {
      // Curve through the midpoints: no sharp corners between seconds.
      const mx = (pts[i - 1][0] + pts[i][0]) / 2, my = (pts[i - 1][1] + pts[i][1]) / 2;
      g.quadraticCurveTo(pts[i - 1][0], pts[i - 1][1], mx, my);
    }
    g.lineTo(pts[pts.length - 1][0], pts[pts.length - 1][1]);
    g.strokeStyle = color; g.lineWidth = 2; g.lineJoin = "round"; g.stroke();
    g.lineTo(w, bottom); g.lineTo(pts[0][0], bottom); g.closePath();
    const fill = g.createLinearGradient(0, 0, 0, bottom);
    fill.addColorStop(0, color + "55"); fill.addColorStop(1, color + "00");
    g.fillStyle = fill; g.fill();
  }
  g.restore();
}

(function frame(now) {
  if (!document.hidden) drawGraph(now);
  requestAnimationFrame(frame);
})(performance.now());

// ---------- OneDrive data ----------
async function loadFolders(k) {
  try { folders[k] = await invoke("onedrive_folders", { account: k, path: "" }); foldersErr[k] = ""; }
  catch (e) { foldersErr[k] = String(e); }
  if (view === k && !$("#overlay").classList.contains("show")) render();
  return folders[k];
}

async function loadQuota() {
  for (const k of Object.keys(ACCOUNTS)) {
    if (!cfg[k].connected) { delete quota[k]; continue; }
    try { quota[k] = await invoke("onedrive_quota", { account: k }); } catch { delete quota[k]; }
  }
  renderSide();
  if (view === "overview" || (isAcct(view) && tab === "settings")) render();
}

// Apple ID, password, then the code Apple sends to the user's devices.
// The password goes to the backend for Apple's check only and is not kept.
function runAppleSignin(box) {
  return new Promise((done) => {
    const fail = (e, again) => { $("#ap-err").textContent = String(e); again(); };
    const askCode = () => {
      box.innerHTML = `<div class="t">${t("iPhone, iPad veya Mac'inize gelen 6 haneli kodu girin.")}</div>
        <div class="field"><input id="ap-code" type="text" inputmode="numeric" maxlength="6" autocomplete="one-time-code" placeholder="000000"></div>
        <button class="btn primary" id="ap-go">${t("Doğrula")}</button><div class="note" id="ap-wait"></div><div class="err" id="ap-err"></div>`;
      $("#ap-code").focus();
      const go = async () => {
        $("#ap-go").disabled = true;
        $("#ap-err").textContent = "";
        // With Advanced Data Protection Apple waits for a second approval on the iPhone.
        const t = setTimeout(() => ($("#ap-wait").textContent = t("Kod kabul edildi. iPhone'da iCloud verilerine web'den erişim onayı bekleniyor (en çok 5 dakika)…")), 4000);
        try { await invoke("icloud_verify", { code: $("#ap-code").value }); ok(); }
        catch (e) { fail(e, () => ($("#ap-go").disabled = false)); }
        finally { clearTimeout(t); if ($("#ap-wait")) $("#ap-wait").textContent = ""; }
      };
      $("#ap-go").onclick = go;
      $("#ap-code").onkeydown = (e) => { if (e.key === "Enter") go(); };
    };
    const ok = async () => {
      cfg = await invoke("get_config");
      box.innerHTML = `<div class="t" style="color:var(--ok)">${t("Oturum açıldı ✓")}</div>`;
      delete folders.icloud; foldersErr.icloud = ""; clearSubs("icloud");
      loadQuota();
      done(true);
    };
    box.innerHTML = `<div class="field"><label>Apple ID</label><input id="ap-id" type="email" autocomplete="username"></div>
      <div class="field"><label>${t("Parola")}</label><input id="ap-pw" type="password" autocomplete="current-password"></div>
      <button class="btn primary" id="ap-go">${ic("apple")}${t("Oturum aç")}</button><div class="note" id="ap-wait"></div><div class="err" id="ap-err"></div>
      <div class="note" style="margin-top:10px">${t("Parolanız yalnızca Apple'ın doğrulaması için kullanılır ve saklanmaz. Gelişmiş Veri Koruması açıksa iPhone'da Ayarlar › Apple ID › iCloud › \"iCloud Verilerine Web'den Eriş\" açık olmalı.")}</div>`;
    $("#ap-id").focus();
    const go = async () => {
      if (!$("#ap-id").value.trim() || !$("#ap-pw").value) { $("#ap-err").textContent = t("Apple ID ve parolayı girin."); return; }
      $("#ap-go").disabled = true;
      $("#ap-err").textContent = "";
      const t = setTimeout(() => ($("#ap-wait").textContent = t("Apple'dan yanıt bekleniyor. iPhone'da bir onay çıkarsa izin verin (en çok 5 dakika)…")), 6000);
      try {
        const needsCode = await invoke("icloud_sign_in", { appleId: $("#ap-id").value, password: $("#ap-pw").value });
        clearTimeout(t);
        needsCode ? askCode() : ok();
      } catch (e) { clearTimeout(t); $("#ap-wait").textContent = ""; fail(e, () => ($("#ap-go").disabled = false)); }
    };
    $("#ap-go").onclick = go;
    $("#ap-pw").onkeydown = (e) => { if (e.key === "Enter") go(); };
  });
}

// Signs in through Microsoft's page in the browser; resolves when done.
async function runSignin(box, k) {
  if (k === "icloud") return runAppleSignin(box);
  box.innerHTML = `<div class="note">${t("Microsoft ile bağlantı kuruluyor…")}</div>`;
  const stop = await listen("signin-url", (e) => {
    box.innerHTML = `<div class="t">${t("Tarayıcıda Microsoft oturum açma sayfası açıldı.")}</div>
      <div class="note">${t("Hesabınızı seçip oturum açın; bitince bu pencere kendiliğinden ilerler.")}</div>
      <div class="note" style="margin-top:10px">${t("Sayfa açılmadıysa bağlantıyı kopyalayıp tarayıcıya yapıştırın:")}
        <button class="btn" data-act="copy" data-v="${esc(e.payload)}">${t("Bağlantıyı kopyala")}</button></div>`;
  });
  try {
    await invoke("onedrive_sign_in", { account: k });
    cfg = await invoke("get_config");
    box.innerHTML = `<div class="t" style="color:var(--ok)">${t("Oturum açıldı ✓")}</div>`;
    delete folders[k]; foldersErr[k] = ""; clearSubs(k);
    loadQuota();
    return true;
  } catch (e) {
    box.innerHTML = `<div class="err">${esc(e)}</div>`;
    return false;
  } finally {
    stop();
  }
}

// ---------- dialogs ----------
function openSupport() {
  openDialog(`<div class="head"><h2 style="margin:0">${t("CloudTide'a destek ol")}</h2></div>
    <div class="body coffee">${ic("coffee").replace('class="i"', 'class="i big"')}
      <p>${t("CloudTide'ı boş zamanlarımda, eşitlemeyi istediğim an durdurabilmek için geliştiriyorum. Reklam yok, abonelik yok, verilerinizi kimseyle paylaşmıyor.")}</p>
      <p>${t("İşinize yaradıysa bir kahve ısmarlayarak destek olabilirsiniz. Her destek yeni özelliklere ve daha fazla bulut hizmetine zaman ayırmamı sağlıyor.")}</p>
      <p>${t("Kahve şart değil: GitHub'da projeye bir yıldız vermeniz de daha çok kişiye ulaşmasını sağlar.")}</p>
      <div class="sup-links">
        <button class="btn" data-act="support-open" data-link="star">${ic("star")} ${t("GitHub'da yıldız ver")}</button>
      </div>
      <p class="note">${t("Bir hata mı buldunuz, bir fikriniz ya da sorunuz mu var? GitHub'a yazın:")}</p>
      <div class="sup-links">
        <button class="btn" data-act="support-open" data-link="bug">${ic("bug")} ${t("Hata bildir")}</button>
        <button class="btn" data-act="support-open" data-link="feature">${ic("bulb")} ${t("İstek / öneri")}</button>
        <button class="btn" data-act="support-open" data-link="question">${ic("question")} ${t("Soru sor")}</button>
      </div>
      <p class="note">${t("Teşekkürler, iyi ki varsınız!")}</p></div>
    <div class="foot"><button class="btn" data-act="close-dialog">${t("Belki sonra")}</button>
      <button class="btn primary" data-act="support-open" data-link="coffee">${ic("coffee")} ${t("Bir kahve ısmarla")}</button></div>`);
}

function openDialog(html) { $("#dialog").innerHTML = html; $("#overlay").classList.add("show"); }
function closeDialog() { $("#overlay").classList.remove("show"); $("#dialog").innerHTML = ""; }

function confirmDialog(title, text, okText) {
  return new Promise((done) => {
    openDialog(`<div class="head"><h1 style="font-size:19px">${title}</h1></div><div class="body">${text}</div>
      <div class="foot"><button class="btn" id="c-no">${t("Vazgeç")}</button><button class="btn primary" id="c-yes">${okText}</button></div>`);
    $("#c-no").onclick = () => { closeDialog(); done(false); };
    $("#c-yes").onclick = () => { closeDialog(); done(true); };
  });
}

async function signinDialog(k) {
  openDialog(`<div class="head"><h1 style="font-size:19px">${t("Oturum aç: {name}", { name: t(ACCOUNTS[k]) })}</h1></div><div class="body" id="si-box"></div>
    <div class="foot"><span></span><button class="btn" id="si-close">${t("Kapat")}</button></div>`);
  $("#si-close").onclick = () => { closeDialog(); render(); };
  const ok = await runSignin($("#si-box"), k);
  if (ok) setTimeout(() => { closeDialog(); render(); }, 900);
}

// ---------- setup wizard ----------
const W = { step: 0, acct: "onedrive", root: "", local: "", localTouched: false, modes: {}, connecting: false };
const STEPS = 5;

function openWizard(startStep, acct) {
  // "Hesap ekle" with OneDrive already connected offers the work account.
  acct = acct || (cfg.onedrive.connected && !cfg.onedrive_business.connected ? "onedrive_business" : "onedrive");
  Object.assign(W, { step: startStep, root: cfg.drive_root, connecting: false });
  pickWizardAccount(acct);
  renderWizard();
}

function pickWizardAccount(k) {
  const a = cfg[k];
  Object.assign(W, { acct: k, local: a.local || W.root + "\\" + ACCOUNTS[k], localTouched: !!a.local, modes: { ...a.folders } });
}

function renderWizard() {
  const steps = Array.from({ length: STEPS }, (_, i) => `<span class="${i <= W.step ? "on" : ""}"></span>`).join("");
  const titles = [t("CloudTide'e hoş geldin"), t("Hangi hesabı ekleyelim?"), t("Oturum aç: {name}", { name: t(ACCOUNTS[W.acct]) }), t("Eşitlenecek klasörler"), t("Her şey hazır")];
  const k = W.acct;
  let body = "";
  if (W.step === 0) {
    body = `<p>${t("CloudTide, OneDrive ve iCloud Drive'ı bu bilgisayardaki klasörlerle eşitler. Eşitleme istediğiniz an duraklatılabilir; hız sınırı ve eşitleme saatlerini Ayarlar'dan belirlersiniz.")}</p>
      <div class="card">${row(t("Drive klasörü"), t("Hesapların klasörleri bunun altına oluşturulur."), `<button class="btn" data-act="w-root">${t("Değiştir…")}</button>`)}<code class="path">${esc(W.root)}</code></div>`;
  } else if (W.step === 1) {
    const choice = (key, note) => `<button class="choice ${k === key ? "on" : ""}" data-act="w-acct" data-v="${key}">${ic(ACCOUNT_ICON[key])}<span><div class="t">${t(ACCOUNTS[key])}${cfg[key].connected ? " ✓" : ""}</div><div class="note">${t(note)}</div></span></button>`;
    body = `${choice("onedrive", "Kişisel Microsoft hesabı ile")}${choice("onedrive_business", "İş veya okul hesabı ile (Microsoft 365)")}
${choice("icloud", "Apple ID ile")}`;
  } else if (W.step === 2) {
    body = cfg[k].connected
      ? `<div class="t" style="color:var(--ok)">${t("Oturum açık ✓")}</div><div class="note">${t("İleri ile klasör seçimine geçin.")}</div>`
      : k === "icloud" ? '<div id="w-signin"></div>'
      : `<div id="w-signin"><button class="btn primary" data-act="w-signin">${ic("user")}${t("Microsoft ile oturum aç")}</button></div>`;
  } else if (W.step === 3) {
    if (!folders[k] && !foldersErr[k]) loadFolders(k).then(() => W.step === 3 && renderWizard());
    body = `<div class="card">${row(t("{name} klasörü", { name: t(ACCOUNTS[k]) }), t("Bu bilgisayarda dosyaların duracağı yer."), `<button class="btn" data-act="w-local">${t("Değiştir…")}</button>`)}<code class="path">${esc(W.local)}</code></div>
      <div style="display:flex;gap:8px;margin-bottom:10px"><button class="btn" data-act="w-all" data-v="on">${t("Tümünü aç")}</button><button class="btn" data-act="w-all" data-v="off">${t("Tümünü kapat")}</button></div>
      ${foldersErr[k] ? `<div class="err">${esc(foldersErr[k])}</div>` : !folders[k] ? `<div class="empty">${t("Klasörler yükleniyor…")}</div>` : `<div class="card folders">${folderRows(k, W.modes)}</div>`}`;
  } else {
    const on = Object.values(W.modes).filter((m) => m !== "off").length;
    body = `<div class="card">
      ${row(t("Drive klasörü"), "", `<code class="path">${esc(W.root)}</code>`)}
      ${row(t("{name} klasörü", { name: t(ACCOUNTS[k]) }), "", `<code class="path">${esc(W.local)}</code>`)}
      ${row(t("Eşitlenecek klasör"), "", `<b>${on}</b>`)}</div>
      <div class="note">${t("Bitir'e bastığınızda seçimler kaydedilir ve açık klasörler hemen eşitlenmeye başlar. Silinen dosyalar her iki tarafta da geri dönüşüm kutusuna gider.")}</div>`;
  }
  const canNext = W.step !== 2 || cfg[k].connected;
  openDialog(`<div class="head"><h1 style="font-size:20px">${titles[W.step]}</h1><div class="steps">${steps}</div></div>
    <div class="body">${body}</div>
    <div class="foot">
      <span>${cfg.setup_done ? `<button class="btn" data-act="w-close">${t("Kapat")}</button>` : ""}${W.step > 0 ? ` <button class="btn" data-act="w-back">${t("Geri")}</button>` : ""}</span>
      ${W.step < STEPS - 1 ? `<button class="btn primary" data-act="w-next" ${canNext ? "" : "disabled"}>${t("İleri")}</button>` : `<button class="btn primary" data-act="w-finish">${t("Bitir")}</button>`}
    </div>`);  // The Apple form is the step itself, not behind a button.
  if (W.step === 2 && k === "icloud" && !cfg.icloud.connected) runSignin($("#w-signin"), k).then((ok) => ok && setTimeout(renderWizard, 700));
}

// ---------- actions ----------
const ACT = {
  "toggle-pause": async () => { await invoke(state === "running" ? "pause_all" : "resume_all"); state = state === "running" ? "paused" : "running"; updateLive(); },
  theme: (el) => { cfg.theme = el.dataset.v; save(); },
  pick: (el) => { cfg[el.dataset.k] = el.dataset.v; save().then(() => setTimeout(movePill, 50)); },
  unit: (el) => { (el.dataset.acct ? cfg[el.dataset.acct] : cfg)[el.dataset.dir + "_unit"] = el.dataset.v; save(); }, // the limit itself stays the same
  "sch-preset": (el) => { cfg.schedule = SCHEDULES[el.dataset.v](); save(); },
  "sch-day": (el) => { const d = +el.dataset.d; cfg.schedule[d] = cfg.schedule[d] === ALL ? 0 : ALL; save(); },
  "sch-hour": (el) => {
    const bit = 1 << +el.dataset.h, full = cfg.schedule.every((m) => m & bit);
    cfg.schedule = cfg.schedule.map((m) => (full ? m & ~bit : m | bit));
    save();
  },
  tab: (el) => { tab = el.dataset.v; if (tab === "settings") loadQuota(); render(); },
  mode: (el) => {
    const k = curAcct(), p = el.dataset.p, v = el.dataset.v;
    const modes = $("#overlay").classList.contains("show") ? W.modes : cfg[k].folders;
    // Root files: the "all root files" setting clears each file's own one.
    if (p === "") for (const [n, , d] of folders[k] || []) if (!d) delete modes[n];
    if (isFileRule(k, p) && picked.has(k + "|" + p)) return ACT.bulk(el); // the whole selection
    if (isFileRule(k, p)) {
      if ((modes[""] || "off") === v) delete modes[p]; else modes[p] = v;
      return modes === W.modes ? rerenderFolders() : save();
    }
    // Subfolders follow the new setting; one that matches its parent needs no rule.
    for (const q of Object.keys(modes)) if (p && q.startsWith(p + "/")) delete modes[q];
    const up = parentOf(p);
    if (up !== null && effMode(modes, up) === v) delete modes[p]; else modes[p] = v;
    if (modes === W.modes) rerenderFolders(); else save();
  },
  bulk: (el) => {
    const k = curAcct(), modes = $("#overlay").classList.contains("show") ? W.modes : cfg[k].folders;
    for (const id of picked) {
      const [a, n] = [id.slice(0, id.indexOf("|")), id.slice(id.indexOf("|") + 1)];
      if (a !== k) continue;
      if ((modes[""] || "off") === el.dataset.v) delete modes[n]; else modes[n] = el.dataset.v;
    }
    if (modes === W.modes) rerenderFolders(); else save();
  },
  "pick-all": () => {
    const k = curAcct(), names = (folders[k] || []).filter((c) => !c[2]).map(([n]) => k + "|" + n);
    const all = names.every((id) => picked.has(id));
    names.forEach((id) => (all ? picked.delete(id) : picked.add(id)));
    rerenderFolders();
  },
  expand: (el) => {
    const k = curAcct(), key = k + "|" + el.dataset.p;
    if (expanded.has(key)) expanded.delete(key);
    else if (el.dataset.p === "") expanded.add(key); // the root files are already listed
    else { expanded.add(key); if (!Array.isArray(subs[key])) return loadSub(k, el.dataset.p); }
    rerenderFolders();
  },
  "reload-folders": () => { delete folders[view]; foldersErr[view] = ""; clearSubs(view); render(); },
  // An account never set up goes through the wizard, so it gets a folder.
  signin: () => (cfg[view].local ? signinDialog(view) : openWizard(2, view)),
  relogin: async () => { await invoke("onedrive_sign_out", { account: view }); cfg = await invoke("get_config"); signinDialog(view); },
  signout: async () => {
    if (!(await confirmDialog(t("Oturumu kapat"), t("CloudTide {name} hesabını eşitlemeyi bırakır. Bu bilgisayardaki klasör ve dosyalar olduğu gibi kalır.", { name: t(ACCOUNTS[view]) }), t("Oturumu kapat")))) return;
    try { await invoke("onedrive_sign_out", { account: view }); } catch (e) { toast(e); }
    cfg = await invoke("get_config"); delete quota[view]; delete folders[view]; render();
  },
  "ask-open": () => openAsk(),
  "ask-later": () => $("#ask").classList.remove("show"),
  "ask-back": () => { ask.step = 0; renderAsk(); },
  "ask-local": () => { ask.step = 1; renderAsk(); },
  "ask-both": () => answerAsk("both"),
  "ask-online": () => answerAsk("online"),
  "ask-off": () => answerAsk("off"),
  "update-check": async (el) => {
    el.disabled = true;
    try {
      update = await invoke("check_update");
      if (!update) toast(t("CloudTide güncel"));
      showUpdate();
    } catch (e) { toast(t("Güncelleme denetlenemedi: {e}", { e })); }
    render();
  },
  "update-install": async (el) => {
    el.disabled = true;
    toast(t("Güncelleme indiriliyor…"));
    try { await invoke("install_update"); } catch (e) { toast(t("Güncelleme kurulamadı: {e}", { e })); el.disabled = false; }
  },
  "sync-now": async () => { await invoke("sync_now"); toast(t("Eşitleme başlatıldı")); },
  "open-local": () => invoke("open_folder", { path: cfg[view].local }).catch(toast),
  "change-local": async () => { const p = await invoke("pick_folder"); if (p) { cfg[view].local = p; save(); } },
  copy: (el) => navigator.clipboard.writeText(el.dataset.v),
  "close-dialog": () => closeDialog(),
  "support-open": (el) => { invoke("open_support", { link: el.dataset.link }).catch((e) => toast(String(e))); closeDialog(); },
  wizard: (el) => openWizard(cfg.setup_done ? 1 : 0, el?.dataset.acct),
  "w-acct": (el) => { pickWizardAccount(el.dataset.v); renderWizard(); },
  "w-root": async () => { const p = await invoke("pick_folder"); if (p) { W.root = p; if (!W.localTouched) W.local = p + "\\" + ACCOUNTS[W.acct]; renderWizard(); } },
  "w-local": async () => { const p = await invoke("pick_folder"); if (p) { W.local = p; W.localTouched = true; renderWizard(); } },
  "w-all": (el) => {
    W.modes = {};
    ["", ...(folders[W.acct] || []).filter((c) => c[2]).map(([n]) => n)].forEach((n) => (W.modes[n] = el.dataset.v));
    rerenderFolders();
  },
  "w-signin": async () => { if (await runSignin($("#w-signin"), W.acct)) setTimeout(renderWizard, 700); },
  "w-back": () => { W.step--; renderWizard(); },
  "w-next": () => { W.step++; renderWizard(); },
  "w-close": () => closeDialog(),
  "w-finish": async () => {
    Object.assign(cfg, { drive_root: W.root, setup_done: true });
    Object.assign(cfg[W.acct], { local: W.local, folders: { ...W.modes } });
    closeDialog();
    view = W.acct; tab = "folders";
    await save();
    invoke("sync_now");
  },
};

document.addEventListener("contextmenu", (e) => { if (!e.target.closest("input, textarea")) e.preventDefault(); });

// The side menu narrows to icons, like the admin panel; the choice is kept.
document.body.classList.toggle("side-mini", localStorage.getItem("sideMini") === "1");

document.addEventListener("click", (e) => {
  if (e.target.closest("#side-toggle")) {
    const mini = document.body.classList.toggle("side-mini");
    localStorage.setItem("sideMini", mini ? "1" : "0");
    renderSide();
    return setTimeout(movePill, 200); // after the width transition
  }
  const nav = e.target.closest("[data-view]");
  if (nav) { view = nav.dataset.view; render(); if (isAcct(view) || view === "overview") loadQuota(); return; }
  if (e.target.closest("#add-account")) return ACT.wizard();
  if (e.target.closest("#support")) return openSupport();
  const file = e.target.closest("[data-file]");
  if (file && !e.target.closest("button")) return pickFile(file.dataset.file, e);
  const el = e.target.closest("[data-act]");
  if (el && !el.disabled) ACT[el.dataset.act]?.(el);
});

// Explorer-style selection of the root files: click, Ctrl+click, Shift+click.
function pickFile(n, e) {
  const k = curAcct(), names = (folders[k] || []).filter((c) => !c[2]).map(([f]) => f), id = k + "|" + n;
  if (e.shiftKey && pickAnchor !== null && names.includes(pickAnchor)) {
    const [a, b] = [names.indexOf(pickAnchor), names.indexOf(n)].sort((x, y) => x - y);
    if (!e.ctrlKey) picked.clear();
    names.slice(a, b + 1).forEach((f) => picked.add(k + "|" + f));
  } else if (e.ctrlKey) {
    picked.has(id) ? picked.delete(id) : picked.add(id);
    pickAnchor = n;
  } else {
    const only = picked.size === 1 && picked.has(id);
    picked.clear();
    if (!only) picked.add(id);
    pickAnchor = n;
  }
  rerenderFolders();
}

document.addEventListener("change", (e) => {
  if (e.target.matches("[data-lang]")) { cfg.lang = e.target.value; return save(); }
  const lim = e.target.closest("[data-limit], [data-limit-manual]");
  if (lim) {
    const dir = lim.dataset.limit || lim.dataset.limitManual, k = lim.dataset.acct || "";
    const o = k ? cfg[k] : cfg, id = k + "|" + dir;
    const div = (o[dir + "_unit"] || "mb") === "mb" ? 1024 : 1;
    if (lim.value === "manual") { manualOpen[id] = true; return render(); }
    const v = parseFloat(lim.value);
    if (!(v >= 0)) return toast(t("Geçerli bir sayı girin"));
    manualOpen[id] = !!lim.dataset.limitManual;
    o[dir + "_kbps"] = Math.round(v * div);
    return save();
  }
  const el = e.target.closest("[data-cfg]");
  if (!el) return;
  const k = el.dataset.cfg;
  cfg[k] = el.type === "checkbox" ? el.checked : el.type === "number" || el.tagName === "SELECT" ? Math.max(0, parseInt(el.value || "0", 10)) : el.value;
  // Update in place the few controls that depend on these settings.
  const min = $('[data-cfg="start_minimized"]');
  if (min) min.disabled = !cfg.start_at_login;
  document.querySelectorAll('[data-act="sch-preset"]').forEach((b) => (b.disabled = !cfg.schedule_on));
  $(".week")?.classList.toggle("off", !cfg.schedule_on);
  save(false);
});

// The tray menu changed a setting (speed limit): show it.
listen("config-changed", async () => { cfg = await invoke("get_config"); render(); });

(async () => {
  cfg = await invoke("get_config");
  version = fmtVersion(await window.__TAURI__.app.getVersion());
  applyTheme();
  await render();
  await listen("ask-delete", async () => { if (await loadAsks()) openAsk(); });
  await listen("update-available", (e) => { update = e.payload; showUpdate(); if (view === "settings") render(); });
  await listen("tick", (e) => {
    state = e.payload.state;
    busy = e.payload.busy;
    samples.push({ up: e.payload.up, down: e.payload.down });
    if (samples.length > MAX_SAMPLES) samples.shift();
    working = e.payload.working || {};
    progress = e.payload.progress || {};
    for (const [k, [up, down]] of Object.entries(e.payload.accounts || {})) {
      const list = acctSamples[k];
      if (!list) continue;
      list.push({ up, down });
      if (list.length > MAX_SAMPLES) list.shift();
    }
    lastSampleAt = performance.now();
    updateLive();
  });
  loadQuota();
  if (!cfg.setup_done) openWizard(0);
})();
