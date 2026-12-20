//! Two-way folder sync between a local folder and OneDrive.
//!
//! One pass: read what changed on OneDrive (Graph delta), scan the local
//! folder, compare both with the state recorded after the last sync
//! (SQLite), then apply the differences. Deletes go to the recycle bin on
//! both sides, and when both sides changed a file both versions are kept.

use crate::control::{Gate, SyncControl};
use crate::limit::{Meter, RateLimit};
use futures_util::StreamExt;
use crate::onedrive::{self, CHUNK, Kind, OneDriveTarget, path_url};
use crate::transfer::{Outcome, run_transfer};
use anyhow::{Context, Result, bail};
use reqwest::StatusCode;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

/// How to reach one OneDrive.
pub struct Drive {
    pub graph: String,
    auth: Auth,
    http: reqwest::Client,
}

enum Auth {
    Account(Kind),
    Fixed(String),
}

impl Drive {
    pub fn account(kind: Kind) -> Self {
        Self { graph: onedrive::GRAPH.into(), auth: Auth::Account(kind), http: crate::http().build().expect("http client") }
    }

    /// A fixed token against any Graph URL; tests use a fake server.
    pub fn fixed(graph: &str, token: &str) -> Self {
        Self { graph: graph.into(), auth: Auth::Fixed(token.into()), http: crate::http().build().expect("http client") }
    }

    async fn token(&self) -> Result<String> {
        match &self.auth {
            Auth::Fixed(t) => Ok(t.clone()),
            Auth::Account(k) => onedrive::saved_token(*k)
                .await?
                .context("OneDrive oturumu yok veya süresi doldu; yeniden oturum açın"),
        }
    }

    /// The bytes `range` of item `id`.
    pub(crate) async fn content_range(&self, id: &str, range: std::ops::Range<u64>) -> Result<reqwest::Response> {
        let url = format!("{}/me/drive/items/{id}/content", self.graph);
        let bytes = format!("bytes={}-{}", range.start, range.end.saturating_sub(1));
        self.call(|h, t| h.get(&url).bearer_auth(t).header("Range", &bytes)).await
    }

    /// Sends a Graph request, waiting out throttling (429 / 503).
    async fn call(&self, build: impl Fn(&reqwest::Client, &str) -> reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let mut tries = 0;
        loop {
            let resp = build(&self.http, &self.token().await?).send().await?;
            let s = resp.status();
            if (s == StatusCode::TOO_MANY_REQUESTS || s == StatusCode::SERVICE_UNAVAILABLE) && tries < 5 {
                tries += 1;
                let wait = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(5u64);
                tokio::time::sleep(Duration::from_secs(wait.min(120))).await;
                continue;
            }
            return Ok(resp);
        }
    }
}

/// How a folder is synced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    Off,
    /// "İsteğe bağlı": placeholders that download when opened.
    OnDemand,
    On,
}

impl From<bool> for Want {
    fn from(on: bool) -> Self {
        if on { Want::On } else { Want::Off }
    }
}

/// Where the files live in the cloud.
pub enum Cloud {
    OneDrive(Drive),
    ICloud(std::sync::Arc<crate::icloud::Client>),
}

impl From<Drive> for Cloud {
    fn from(d: Drive) -> Self {
        Cloud::OneDrive(d)
    }
}

impl Cloud {
    pub fn name(&self) -> &'static str {
        match self {
            Cloud::OneDrive(_) => "OneDrive",
            Cloud::ICloud(_) => "iCloud",
        }
    }

    /// The bytes `range` of a file ("İsteğe bağlı" opens).
    pub(crate) async fn content_range(&self, id: &str, range: std::ops::Range<u64>) -> Result<reqwest::Response> {
        match self {
            Cloud::OneDrive(d) => d.content_range(id, range).await,
            Cloud::ICloud(c) => c.content(id, range.start, Some(range.end)).await,
        }
    }
}

/// Which folders are synced. A rule ("Arlode/Tasarım", on) covers that
/// folder and everything below it; the deepest rule over a path wins, so a
/// subfolder can be turned off inside a synced folder, or on inside one
/// that is not.
#[derive(Clone)]
pub struct Scope {
    rules: Vec<(String, Want)>,
    root_files: Want,
}

impl Scope {
    pub fn new(rules: impl IntoIterator<Item = (impl AsRef<str>, impl Into<Want>)>, root_files: impl Into<Want>) -> Self {
        let rules = rules.into_iter().map(|(p, w)| (p.as_ref().trim_matches('/').to_lowercase(), w.into())).filter(|(p, _)| !p.is_empty()).collect();
        Self { rules, root_files: root_files.into() }
    }

    /// How `path` is synced.
    fn want(&self, path: &str) -> Want {
        let path = path.to_lowercase();
        if !path.contains('/') && self.rule(&path).is_none() {
            return self.root_files; // a file in the root (a root folder always has a rule)
        }
        self.rule(&path).unwrap_or(Want::Off)
    }

    /// Files under `path` are placeholders, downloaded when opened.
    pub fn on_demand(&self, path: &str) -> bool {
        self.want(path) == Want::OnDemand
    }

    /// Any folder is "İsteğe bağlı": the account folder must be a cloud folder.
    pub fn uses_on_demand(&self) -> bool {
        self.root_files == Want::OnDemand || self.rules.iter().any(|(_, w)| *w == Want::OnDemand)
    }

    // shortcut: to_lowercase folds "I" to "i", never to "ı", so "TASARIM" and
    // "Tasarım" are different here (as in the engine's keys); fold Turkish
    // case if folders differing only by that case show up.
    /// The deepest rule over `path` (lowercase).
    fn rule(&self, path: &str) -> Option<Want> {
        let over = |k: &str| path == k || path.strip_prefix(k).is_some_and(|r| r.starts_with('/'));
        self.rules.iter().filter(|(k, _)| over(k)).max_by_key(|(k, _)| k.len()).map(|(_, on)| *on)
    }

    /// A rule synced (`true`) or off (`false`) somewhere strictly below `path`.
    fn below(&self, path: &str, synced: bool) -> bool {
        self.rules.iter().any(|(k, w)| (*w != Want::Off) == synced && k.strip_prefix(path).is_some_and(|r| r.starts_with('/')))
    }

    pub(crate) fn contains(&self, path: &str, dir: bool) -> bool {
        let path = path.to_lowercase();
        if !dir && !path.contains('/') {
            return self.rule(&path).unwrap_or(self.root_files) != Want::Off; // a root file may have its own rule
        }
        // A folder that only holds a selected subfolder is kept as the way there.
        self.rule(&path).is_some_and(|w| w != Want::Off) || (dir && self.below(&path, true))
    }

    /// Everything inside `path` is synced, so the folder can be deleted in
    /// one call without taking unsynced files with it.
    fn whole(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        self.rule(&path).is_some_and(|w| w != Want::Off) && !self.below(&path, false)
    }
}

pub struct Job {
    pub drive: Cloud,
    pub local: PathBuf,
    /// Sync state of this account (SQLite).
    pub db: PathBuf,
    pub scope: Scope,
    pub ctl: SyncControl,
    pub up: RateLimit,
    pub down: RateLimit,
    pub up_meter: Meter,
    pub down_meter: Meter,
    /// Paths deleted here that the user agreed to delete in the cloud too.
    /// Any other local delete is held and listed in `Report::ask_delete`.
    pub delete_ok: Vec<String>,
    /// Paths to compare afresh, so the cloud copy comes back (as a
    /// placeholder where the path is "Online"): "delete only here".
    pub refetch: Vec<String>,
}

/// `key` is `path` or inside it (both compared lower-case).
fn under(key: &str, path: &str) -> bool {
    let path = path.trim_matches('/').to_lowercase();
    key == path || key.strip_prefix(&path).is_some_and(|r| r.starts_with('/'))
}

pub enum Event {
    /// What is being done right now.
    Busy(String),
    /// A finished change, worth a line in the activity log.
    Done(String),
    Failed(String),
    /// Files to transfer in this pass and how many are finished (failed ones count as finished).
    Progress(Progress),
}

#[derive(Default, Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
    pub done_files: u64,
    pub done_bytes: u64,
}

#[derive(Default, Debug, PartialEq)]
pub struct Report {
    pub uploaded: usize,
    pub downloaded: usize,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub conflicts: usize,
    pub failed: usize,
    pub stopped: bool,
    /// Deleted here, still in the cloud, waiting for the user's answer.
    pub ask_delete: Vec<String>,
}

impl Report {
    fn add(&mut self, o: &Report) {
        self.uploaded += o.uploaded;
        self.downloaded += o.downloaded;
        self.deleted_local += o.deleted_local;
        self.deleted_remote += o.deleted_remote;
        self.conflicts += o.conflicts;
        self.failed += o.failed;
    }
}

/// Files moved at the same time.
const PARALLEL: usize = 6;

#[derive(Clone, Debug)]
struct Local {
    path: String,
    dir: bool,
    size: u64,
    mtime: i64,
    /// A placeholder whose contents are still on OneDrive only.
    offline: bool,
}

#[derive(Clone, Debug)]
struct Remote {
    id: String,
    path: String,
    dir: bool,
    size: u64,
    /// Changes only when the content changes.
    tag: String,
    mtime: i64,
}

/// A path as it was after its last sync.
#[derive(Clone, Debug, PartialEq)]
struct Base {
    dir: bool,
    size: u64,
    /// Local modified time.
    mtime: i64,
    /// Remote content tag; `None` right after an upload, until the next
    /// delta reports what OneDrive made of it.
    tag: Option<String>,
}

const DIR: Base = Base { dir: true, size: 0, mtime: 0, tag: None };

#[derive(Debug)]
enum Act {
    Record(Base),
    Forget,
    DelLocal(Local),
    DelRemote(Remote),
    MkLocal(Remote),
    MkRemote(Local),
    Download(Remote),
    Upload(Local),
    Conflict(Local, Remote),
    /// A downloaded file in an "İsteğe bağlı" folder becomes a placeholder.
    Settle(Remote),
}

impl Act {
    /// Execution order: deletes, then folders (parents first), then files.
    fn phase(&self) -> u8 {
        match self {
            Act::Record(_) | Act::Forget => 0,
            Act::DelLocal(_) | Act::DelRemote(_) => 1,
            Act::MkLocal(_) | Act::MkRemote(_) => 2,
            Act::Download(_) | Act::Upload(_) | Act::Settle(_) => 3,
            Act::Conflict(..) => 4,
        }
    }
}

/// Decides what to do with every path. Keys are lower-case paths, since
/// both Windows and OneDrive ignore case.
fn plan(local: &HashMap<String, Local>, remote: &HashMap<String, Remote>, base: &HashMap<String, Base>, scope: &Scope) -> Vec<(String, Act)> {
    let keys: BTreeSet<&String> = local.keys().chain(remote.keys()).chain(base.keys()).collect();
    let mut acts = Vec::new();
    for k in keys {
        let (l, r, b) = (local.get(k), remote.get(k), base.get(k));
        let l_ch = match (l, b) {
            (Some(l), Some(b)) => l.dir != b.dir || (!l.dir && (l.size != b.size || l.mtime != b.mtime)),
            (l, b) => l.is_some() != b.is_some(),
        };
        let r_ch = match (r, b) {
            (Some(r), Some(b)) => r.dir != b.dir || (!r.dir && b.tag.as_ref().map_or(r.size != b.size, |t| *t != r.tag)),
            (r, b) => r.is_some() != b.is_some(),
        };
        let push = |l: &Local| match (l.dir, r) {
            (true, Some(r)) if r.dir => Act::Record(DIR),
            (true, _) => Act::MkRemote(l.clone()),
            (false, _) => Act::Upload(l.clone()),
        };
        let pull = |r: &Remote| match (r.dir, l) {
            (true, Some(l)) if l.dir => Act::Record(DIR),
            (true, _) => Act::MkLocal(r.clone()),
            (false, _) => Act::Download(r.clone()),
        };
        let act = match (l_ch, r_ch, l, r) {
            (false, false, _, Some(r)) if !r.dir && b.is_some_and(|b| b.tag.is_none()) => {
                Some(Act::Record(Base { tag: Some(r.tag.clone()), ..b.unwrap().clone() }))
            }
            // The folder's setting changed between "Açık" and "İsteğe bağlı".
            (false, false, Some(l), Some(r)) if !l.dir && !r.dir && l.offline && !scope.on_demand(k) => Some(Act::Download(r.clone())),
            // shortcut: a file opened (so downloaded) in an "İsteğe bağlı" folder
            // is looked at again every pass; keep a "placeholder" flag in the
            // database if that gets slow on very large folders.
            (false, false, Some(l), Some(r)) if !l.dir && !r.dir && !l.offline && scope.on_demand(k) => Some(Act::Settle(r.clone())),
            (false, false, ..) => None,
            (_, _, None, None) => Some(Act::Forget),
            (true, false, Some(l), _) => Some(push(l)),
            (true, false, None, Some(r)) => Some(Act::DelRemote(r.clone())),
            (false, true, _, Some(r)) => Some(pull(r)),
            (false, true, Some(l), None) => Some(Act::DelLocal(l.clone())),
            // Both changed. A deleted side loses to a changed one.
            (true, true, None, Some(r)) => Some(pull(r)),
            (true, true, Some(l), None) => Some(push(l)),
            (true, true, Some(l), Some(r)) => match (l.dir, r.dir) {
                (true, true) => Some(Act::Record(DIR)),
                (false, false) if l.size == r.size && l.mtime == r.mtime => {
                    Some(Act::Record(Base { dir: false, size: l.size, mtime: l.mtime, tag: Some(r.tag.clone()) }))
                }
                (false, false) => Some(Act::Conflict(l.clone(), r.clone())),
                _ => None, // a file on one side, a folder on the other: leave both alone
            },
        };
        if let Some(a) = act {
            acts.push((k.clone(), a));
        }
    }
    collapse_folder_deletes(&mut acts, scope);
    acts.sort_by(|(ka, a), (kb, b)| a.phase().cmp(&b.phase()).then(ka.cmp(kb)));
    acts
}

/// A deleted folder goes in one call with everything in it, unless
/// something inside is kept or changed: then only its files go.
fn collapse_folder_deletes(acts: &mut Vec<(String, Act)>, scope: &Scope) {
    let mut drop = vec![false; acts.len()];
    for i in 0..acts.len() {
        let local = match &acts[i].1 {
            Act::DelLocal(l) if l.dir => true,
            Act::DelRemote(r) if r.dir => false,
            _ => continue,
        };
        let prefix = format!("{}/", acts[i].0);
        let inside = (i + 1..acts.len()).take_while(|&j| acts[j].0.starts_with(&prefix));
        let all_gone = inside.clone().all(|j| match &acts[j].1 {
            Act::DelLocal(_) => local,
            Act::DelRemote(_) => !local,
            Act::Forget => true,
            _ => false,
        });
        if !scope.whole(&acts[i].0) {
            // Unsynced files may be in there: delete only what is synced,
            // and forget the folder; the other side brings it back if it
            // still has it.
            acts[i].1 = Act::Forget;
            continue;
        }
        for j in inside {
            drop[j] |= all_gone;
        }
        drop[i] |= !all_gone;
    }
    let mut it = drop.into_iter();
    acts.retain(|_| !it.next().unwrap());
}

// ---------- state database ----------

struct Db(Mutex<Connection>);

struct Row {
    id: String,
    parent: Option<String>,
    name: String,
    kind: i64,
    size: i64,
    tag: String,
    mtime: i64,
}

const FILE: i64 = 0;
const FOLDER: i64 = 1;
const SKIP: i64 = 2; // OneNote notebooks, shared items: not plain files
const ROOT: i64 = 3;

impl Db {
    fn open(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut c = Connection::open(path)?;
        // A damaged file (power cut, disk fault) would fail or hang every pass:
        // keep it aside and start over. With no history nothing is deleted on
        // either side; the next pass lists the cloud and compares afresh.
        let ok: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).unwrap_or_default();
        if ok != "ok" {
            drop(c);
            for ext in ["db", "db-wal", "db-shm"] {
                let (from, to) = (path.with_extension(ext), path.with_extension(format!("{ext}.bozuk")));
                let _ = std::fs::remove_file(&to);
                if from.exists() {
                    std::fs::rename(&from, &to).with_context(|| format!("bozuk eşitleme kaydı kenara alınamadı: {}", from.display()))?;
                }
            }
            c = Connection::open(path)?;
        }
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS remote(id TEXT PRIMARY KEY, parent TEXT, name TEXT, kind INTEGER, size INTEGER, tag TEXT, mtime INTEGER);
             CREATE TABLE IF NOT EXISTS base(key TEXT PRIMARY KEY, dir INTEGER, size INTEGER, mtime INTEGER, tag TEXT);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT);",
        )?;
        Ok(Self(Mutex::new(c)))
    }

    fn meta(&self, k: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0)).optional()?)
    }

    fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.0.lock().unwrap().execute("INSERT OR REPLACE INTO meta(k,v) VALUES(?1,?2)", [k, v])?;
        Ok(())
    }

    /// Drops what is known about the remote side; the next pass lists the
    /// whole drive again ("Tam yeniden eşitleme").
    fn clear_remote(&self) -> Result<()> {
        self.0.lock().unwrap().execute_batch("DELETE FROM remote; DELETE FROM meta WHERE k='delta';")?;
        Ok(())
    }

    fn apply_delta(&self, items: &[DItem]) -> Result<()> {
        let mut c = self.0.lock().unwrap();
        let tx = c.transaction()?;
        for i in items {
            if i.deleted.is_some() {
                tx.execute("DELETE FROM remote WHERE id=?1", [&i.id])?;
                continue;
            }
            let kind = if i.root.is_some() {
                ROOT
            } else if i.package.is_some() || i.remote_item.is_some() {
                SKIP
            } else if i.folder.is_some() {
                FOLDER
            } else if i.file.is_some() {
                FILE
            } else {
                SKIP
            };
            let hash = i.file.as_ref().and_then(|f| f.hashes.as_ref()?.quick_xor_hash.clone());
            let tag = hash.or_else(|| i.c_tag.clone()).or_else(|| i.e_tag.clone()).unwrap_or_default();
            let when = i.file_system_info.as_ref().and_then(|f| f.last_modified_date_time.as_deref());
            let mtime = when
                .or(i.last_modified_date_time.as_deref())
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map_or(0, |t| t.timestamp());
            tx.execute(
                "INSERT OR REPLACE INTO remote(id,parent,name,kind,size,tag,mtime) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    i.id,
                    i.parent_reference.as_ref().and_then(|p| p.id.clone()),
                    i.name.clone().unwrap_or_default(),
                    kind,
                    i.size.unwrap_or(0) as i64,
                    tag,
                    mtime
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn remote_rows(&self) -> Result<Vec<Row>> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id,parent,name,kind,size,tag,mtime FROM remote")?;
        let rows = st.query_map([], |r| {
            Ok(Row {
                id: r.get(0)?,
                parent: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                size: r.get(4)?,
                tag: r.get(5)?,
                mtime: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn base(&self) -> Result<HashMap<String, Base>> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT key,dir,size,mtime,tag FROM base")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Base { dir: r.get(1)?, size: r.get::<_, i64>(2)? as u64, mtime: r.get(3)?, tag: r.get(4)? },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn set_base(&self, key: &str, b: &Base) -> Result<()> {
        self.0.lock().unwrap().execute(
            "INSERT OR REPLACE INTO base(key,dir,size,mtime,tag) VALUES(?1,?2,?3,?4,?5)",
            params![key, b.dir, b.size as i64, b.mtime, b.tag],
        )?;
        Ok(())
    }

    /// Forgets `key` and everything below it.
    fn forget(&self, key: &str) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .execute("DELETE FROM base WHERE key=?1 OR substr(key,1,length(?1)+1)=?1||'/'", [key])?;
        Ok(())
    }
}

/// Paths of the remote items inside `scope`, from the id -> parent links
/// (delta responses carry no paths).
fn remote_snapshot(rows: &[Row], scope: &Scope) -> HashMap<String, Remote> {
    let by_id: HashMap<&str, &Row> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let path_of = |row: &Row| -> Option<String> {
        let mut names = Vec::new();
        let mut cur = row;
        loop {
            match cur.kind {
                ROOT => break,
                SKIP => return None,
                _ => names.push(cur.name.as_str()),
            }
            cur = by_id.get(cur.parent.as_deref()?)?; // an orphan was deleted with its parent
            if names.len() > 512 {
                return None;
            }
        }
        names.reverse();
        Some(names.join("/"))
    };
    let mut out = HashMap::new();
    for row in rows.iter().filter(|r| r.kind == FILE || r.kind == FOLDER) {
        let dir = row.kind == FOLDER;
        if let Some(path) = path_of(row).filter(|p| scope.contains(p, dir)) {
            let r = Remote {
                id: row.id.clone(),
                dir,
                size: if dir { 0 } else { row.size as u64 },
                tag: row.tag.clone(),
                mtime: row.mtime,
                path: path.clone(),
            };
            out.insert(path.to_lowercase(), r);
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DItem {
    id: String,
    name: Option<String>,
    parent_reference: Option<ParentRef>,
    file: Option<FileFacet>,
    folder: Option<serde_json::Value>,
    root: Option<serde_json::Value>,
    deleted: Option<serde_json::Value>,
    package: Option<serde_json::Value>,
    remote_item: Option<serde_json::Value>,
    size: Option<u64>,
    c_tag: Option<String>,
    e_tag: Option<String>,
    file_system_info: Option<FsInfo>,
    last_modified_date_time: Option<String>,
}

#[derive(Deserialize)]
struct ParentRef {
    id: Option<String>,
}

#[derive(Deserialize)]
struct FileFacet {
    hashes: Option<Hashes>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hashes {
    quick_xor_hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FsInfo {
    last_modified_date_time: Option<String>,
}

// ---------- local side ----------

fn mtime_of(md: &std::fs::Metadata) -> i64 {
    md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// Files that are never synced: our partial downloads and Office / system
/// helper files.
fn ignored(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".dcpart") || n.starts_with("~$") || n.starts_with(".~lock") || n == "desktop.ini" || n == "thumbs.db"
}

fn scan(root: &Path, scope: &Scope) -> Result<HashMap<String, Local>> {
    let mut out = HashMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        // Every error stops the pass: a folder we could not read would
        // otherwise look deleted and be deleted on OneDrive too.
        for e in std::fs::read_dir(&dir).with_context(|| format!("{} okunamadı", dir.display()))? {
            let e = e?;
            let Some(name) = e.file_name().to_str().map(str::to_string) else { continue };
            let ft = e.file_type()?;
            if ignored(&name) || ft.is_symlink() {
                continue;
            }
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            let is_dir = ft.is_dir();
            if !scope.contains(&path, is_dir) {
                continue;
            }
            let md = e.metadata()?;
            let size = if is_dir { 0 } else { md.len() };
            let offline = !is_dir && crate::ondemand::is_offline(&md);
            out.insert(path.to_lowercase(), Local { path: path.clone(), dir: is_dir, size, mtime: mtime_of(&md), offline });
            if is_dir {
                stack.push((e.path(), path));
            }
        }
    }
    Ok(out)
}

/// "dir/rapor.docx" -> "dir/rapor (çakışma 2026-12-20 1530).docx"
fn conflict_name(path: &str) -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M");
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i..]),
        _ => (file, ""),
    };
    let name = format!("{stem} (çakışma {stamp}){ext}");
    if dir.is_empty() { name } else { format!("{dir}/{name}") }
}

/// "Tam yeniden eşitleme": the next pass lists the whole drive again and
/// re-compares every file. What was synced is remembered, so nothing is
/// downloaded or deleted just because of this.
// ---------- the pass ----------

impl Job {
    pub async fn run(&self, on: &(dyn Fn(Event) + Send + Sync)) -> Result<Report> {
        let db = Db::open(&self.db)?;
        let mut gate = self.ctl.gate();
        let mut report = Report::default();

        on(Event::Busy(format!("{}'daki değişiklikler alınıyor", self.drive.name())));
        let remote = match &self.drive {
            Cloud::OneDrive(d) => {
                if !self.pull(d, &db, &mut gate, on).await? {
                    report.stopped = true;
                    return Ok(report);
                }
                remote_snapshot(&db.remote_rows()?, &self.scope)
            }
            // shortcut: iCloud has no change feed, so every pass lists the
            // selected folders again; fine for normal folders, slow for huge ones.
            Cloud::ICloud(c) => c
                .walk(|p| self.scope.contains(p, true))
                .await?
                .into_iter()
                .filter(|e| self.scope.contains(&e.path, e.dir))
                .map(|e| (e.path.to_lowercase(), Remote { id: e.id, path: e.path, dir: e.dir, size: e.size, tag: e.etag, mtime: e.mtime }))
                .collect(),
        };

        let mut base = db.base()?;
        if !base.is_empty() && !self.local.is_dir() {
            // An unplugged disk or a removed folder must not empty OneDrive.
            bail!("Yerel klasör bulunamadı: {}", self.local.display());
        }
        std::fs::create_dir_all(&self.local)?;
        // A new or emptied local folder (moved, renamed, deleted by hand) means
        // "start over", never "the user deleted everything": forget, then download.
        if !base.is_empty() && std::fs::read_dir(&self.local)?.next().is_none() {
            for k in base.keys().cloned().collect::<Vec<_>>() {
                db.forget(&k)?;
            }
            base.clear();
        }
        // Forget what left the selection, so turning a folder on again later
        // compares afresh instead of deleting what is missing on one side.
        for (k, b) in base.clone() {
            if !self.scope.contains(&k, b.dir) {
                db.forget(&k)?;
                base.remove(&k);
            }
        }

        for k in base.keys().filter(|k| self.refetch.iter().any(|p| under(k, p))).cloned().collect::<Vec<_>>() {
            db.forget(&k)?;
            base.remove(&k);
        }

        on(Event::Busy("Yerel klasör taranıyor".into()));
        let (root, scope) = (self.local.clone(), self.scope.clone());
        let local = tokio::task::spawn_blocking(move || scan(&root, &scope)).await??;

        let mut acts = plan(&local, &remote, &base, &self.scope);
        // A delete made here reaches the cloud only once the user says so.
        acts.retain(|(k, a)| match a {
            Act::DelRemote(r) if !self.delete_ok.iter().any(|p| under(k, p)) => {
                report.ask_delete.push(r.path.clone());
                false
            }
            _ => true,
        });
        // Bytes each transfer moves; placeholders and the rest move none worth counting.
        let weight = |a: &Act| match a {
            Act::Download(r) if !self.scope.on_demand(&r.path) => Some(r.size),
            Act::Upload(l) => Some(l.size),
            Act::Conflict(l, r) => Some(l.size + r.size),
            _ => None,
        };
        let total = acts.iter().filter_map(|(_, a)| weight(a)).fold(Progress::default(), |p, b| Progress { files: p.files + 1, bytes: p.bytes + b, ..p });
        let progress = std::sync::Mutex::new(total);
        let finish = |w: Option<u64>| {
            if let Some(b) = w {
                let mut p = progress.lock().unwrap();
                p.done_files += 1;
                p.done_bytes += b;
                on(Event::Progress(*p));
            }
        };
        if total.files > 0 {
            on(Event::Progress(total));
        }
        let (files, rest): (Vec<_>, Vec<_>) = acts.into_iter().partition(|(_, a)| a.phase() == 3);
        let (before, after): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(_, a)| a.phase() < 3);
        for (key, act) in before {
            if !self.step(&db, &key, act, &mut gate, on, &mut report).await {
                return Ok(report);
            }
        }
        // OneDrive makes every file wait about two seconds before its bytes
        // flow, so files go several at a time; each holds its own gate, so
        // pause and stop still reach all of them at once.
        let mut runs = futures_util::stream::iter(files)
            .map(|(key, act)| {
                let db = &db;
                async move {
                    let (mut gate, mut r) = (self.ctl.gate(), Report::default());
                    let w = weight(&act);
                    let go = self.step(db, &key, act, &mut gate, on, &mut r).await;
                    if go {
                        finish(w);
                    }
                    (go, r)
                }
            })
            .buffer_unordered(PARALLEL);
        while let Some((go, r)) = runs.next().await {
            report.add(&r);
            report.stopped |= !go;
        }
        drop(runs);
        if report.stopped {
            return Ok(report);
        }
        for (key, act) in after {
            let w = weight(&act);
            if !self.step(&db, &key, act, &mut gate, on, &mut report).await {
                break;
            }
            finish(w);
        }
        Ok(report)
    }

    /// One act; `false` when paused into a stop.
    async fn step(&self, db: &Db, key: &str, act: Act, gate: &mut Gate, on: &(dyn Fn(Event) + Send + Sync), report: &mut Report) -> bool {
        if gate.checkpoint().await.is_err() {
            report.stopped = true;
            return false;
        }
        match self.apply(db, key, act, gate, on, report).await {
            Ok(true) => true,
            Ok(false) => {
                report.stopped = true;
                false
            }
            Err(e) => {
                report.failed += 1;
                on(Event::Failed(format!("{e:#}")));
                true
            }
        }
    }

    /// Reads OneDrive changes into the database. `false` when stopped.
    async fn pull(&self, drive: &Drive, db: &Db, gate: &mut Gate, on: &(dyn Fn(Event) + Send + Sync)) -> Result<bool> {
        let start = format!(
            "{}/me/drive/root/delta?$select=id,name,parentReference,file,folder,root,deleted,package,remoteItem,size,cTag,eTag,fileSystemInfo,lastModifiedDateTime",
            drive.graph
        );
        let mut url = db.meta("delta")?.unwrap_or_else(|| start.clone());
        let mut seen = 0;
        loop {
            if gate.checkpoint().await.is_err() {
                return Ok(false);
            }
            let resp = drive.call(|h, t| h.get(&url).bearer_auth(t)).await?;
            if resp.status() == StatusCode::GONE && url != start {
                // The saved position expired: list the whole drive again.
                db.clear_remote()?;
                url = start.clone();
                continue;
            }
            #[derive(Deserialize)]
            struct Page {
                value: Vec<DItem>,
                #[serde(rename = "@odata.nextLink")]
                next: Option<String>,
                #[serde(rename = "@odata.deltaLink")]
                delta: Option<String>,
            }
            let page: Page = resp.error_for_status().context("OneDrive değişiklik listesi")?.json().await?;
            db.apply_delta(&page.value)?;
            // A first listing of a big drive takes many minutes: show it moving.
            seen += page.value.len();
            on(Event::Busy(format!("{}'daki değişiklikler alınıyor ({seen} öğe)", self.drive.name())));
            match (page.next, page.delta) {
                (Some(next), _) => url = next,
                (None, Some(d)) => {
                    db.set_meta("delta", &d)?;
                    return Ok(true);
                }
                _ => bail!("OneDrive değişiklik listesi yarım geldi"),
            }
        }
    }

    /// Applies one decision. `Ok(false)` = stopped by the user.
    async fn apply(
        &self,
        db: &Db,
        key: &str,
        act: Act,
        gate: &mut Gate,
        on: &(dyn Fn(Event) + Send + Sync),
        report: &mut Report,
    ) -> Result<bool> {
        match act {
            Act::Record(b) => db.set_base(key, &b)?,
            Act::Forget => db.forget(key)?,
            Act::MkLocal(r) => {
                std::fs::create_dir_all(self.local.join(&r.path))?;
                db.set_base(key, &DIR)?;
            }
            Act::MkRemote(l) => {
                match &self.drive {
                    Cloud::OneDrive(d) => {
                        let (parent, name) = l.path.rsplit_once('/').unwrap_or(("", &l.path));
                        let url = path_url(&d.graph, parent, "children");
                        let body = serde_json::json!({ "name": name, "folder": {}, "@microsoft.graph.conflictBehavior": "fail" });
                        let resp = d.call(|h, t| h.post(&url).bearer_auth(t).json(&body)).await?;
                        if !(resp.status().is_success() || resp.status() == StatusCode::CONFLICT) {
                            bail!("{}: klasör oluşturulamadı ({})", l.path, resp.status());
                        }
                    }
                    Cloud::ICloud(c) => c.mkdir(&l.path).await?,
                }
                db.set_base(key, &DIR)?;
            }
            Act::DelLocal(l) => {
                let p = self.local.join(&l.path);
                if let Ok(md) = std::fs::metadata(&p) {
                    if !l.dir && (md.len() != l.size || mtime_of(&md) != l.mtime) {
                        bail!("{}: bu sırada değişti, silinmedi", l.path);
                    }
                    if crate::ondemand::is_offline(&md) {
                        // Only a stand-in; moving it to the recycle bin would download it first.
                        std::fs::remove_file(&p)?;
                    } else {
                        trash::delete(&p).with_context(|| format!("{}: geri dönüşüm kutusuna taşınamadı", l.path))?;
                    }
                }
                db.forget(key)?;
                report.deleted_local += 1;
                on(Event::Done(format!("Bu bilgisayardan silindi (geri dönüşüm kutusunda): {}", l.path)));
            }
            Act::DelRemote(r) => {
                match &self.drive {
                    Cloud::OneDrive(d) => {
                        let url = format!("{}/me/drive/items/{}", d.graph, r.id);
                        let resp = d.call(|h, t| h.delete(&url).bearer_auth(t)).await?;
                        if !(resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND) {
                            bail!("{}: OneDrive'dan silinemedi ({})", r.path, resp.status());
                        }
                    }
                    Cloud::ICloud(c) => c.trash(&r.id, &r.tag).await.with_context(|| r.path.clone())?,
                }
                db.forget(key)?;
                report.deleted_remote += 1;
                on(Event::Done(format!("{}'dan silindi (çöp kutusunda): {}", self.drive.name(), r.path)));
            }
            Act::Download(r) => {
                let expect = std::fs::metadata(self.local.join(&r.path)).ok().map(|md| Local {
                    path: r.path.clone(),
                    dir: md.is_dir(),
                    size: md.len(),
                    mtime: mtime_of(&md),
                    offline: false,
                });
                // Only replace the file the scan saw; a newer edit wins next pass.
                if self.scope.on_demand(&r.path) {
                    self.place(db, key, &r, expect.as_ref())?;
                    on(Event::Done(format!("İsteğe bağlı olarak eklendi: {}", r.path)));
                    return Ok(true);
                }
                if !self.download(db, key, &r, expect.as_ref(), gate, on).await? {
                    return Ok(false);
                }
                report.downloaded += 1;
                on(Event::Done(format!("İndirildi: {}", r.path)));
            }
            Act::Upload(l) => {
                if !self.upload(db, key, &l, gate, on).await? {
                    return Ok(false);
                }
                report.uploaded += 1;
                on(Event::Done(format!("Gönderildi: {}", l.path)));
            }
            Act::Conflict(l, r) => {
                let copy = conflict_name(&l.path);
                std::fs::rename(self.local.join(&l.path), self.local.join(&copy))
                    .with_context(|| format!("{}: çakışma kopyası oluşturulamadı", l.path))?;
                report.conflicts += 1;
                on(Event::Done(format!("Çakışma: iki tarafta da değişmiş, ikisi de korundu → {copy}")));
                if self.scope.on_demand(&r.path) {
                    self.place(db, key, &r, None)?;
                } else if !self.download(db, key, &r, None, gate, on).await? {
                    return Ok(false);
                }
                let md = std::fs::metadata(self.local.join(&copy))?;
                let c = Local { path: copy.clone(), dir: false, size: md.len(), mtime: mtime_of(&md), offline: false };
                if !self.upload(db, &copy.to_lowercase(), &c, gate, on).await? {
                    return Ok(false);
                }
            }
            Act::Settle(r) => {
                // A file in use stays as it is until a later pass.
                if crate::ondemand::release(&self.local.join(&r.path), &r.id).unwrap_or(false) {
                    on(Event::Done(format!("Yer açıldı (isteğe bağlı): {}", r.path)));
                }
            }
        }
        Ok(true)
    }

    /// Puts an "İsteğe bağlı" placeholder for `r` in place of the file the scan saw.
    fn place(&self, db: &Db, key: &str, r: &Remote, expect: Option<&Local>) -> Result<()> {
        let dest = self.local.join(&r.path);
        if let Ok(md) = std::fs::metadata(&dest) {
            if !expect.is_some_and(|l| !l.dir && md.len() == l.size && mtime_of(&md) == l.mtime) {
                bail!("{}: bu sırada bu bilgisayarda değişti; sonraki eşitlemede ikisi de korunacak", r.path);
            }
            // The older version; OneDrive keeps it in the file's version history.
            std::fs::remove_file(&dest).with_context(|| format!("{}: yerine konamadı (dosya açık olabilir)", r.path))?;
        }
        crate::ondemand::create_placeholder(&dest, &r.id, r.size, r.mtime)
            .with_context(|| format!("{}: isteğe bağlı dosya oluşturulamadı", r.path))?;
        db.set_base(key, &Base { dir: false, size: r.size, mtime: r.mtime, tag: Some(r.tag.clone()) })
    }

    async fn upload(&self, db: &Db, key: &str, l: &Local, gate: &mut Gate, on: &(dyn Fn(Event) + Send + Sync)) -> Result<bool> {
        let src = self.local.join(&l.path);
        let d = match &self.drive {
            Cloud::OneDrive(d) => d,
            Cloud::ICloud(c) => {
                if gate.checkpoint().await.is_err() {
                    return Ok(false);
                }
                on(Event::Busy(format!("Gönderiliyor: {}", l.path)));
                let up = c.upload(&src, &l.path, l.size, l.mtime, &self.ctl, &self.up, &self.up_meter).await;
                if !up.with_context(|| format!("{}: gönderilemedi", l.path))? {
                    return Ok(false);
                }
                let md = std::fs::metadata(&src)?;
                if md.len() == l.size && mtime_of(&md) == l.mtime {
                    db.set_base(key, &Base { dir: false, size: l.size, mtime: l.mtime, tag: None })?;
                }
                return Ok(true);
            }
        };
        // Keyed by content too: a file edited between two runs starts a new upload.
        let id = format!("{}|{}|{}|{}", self.db.display(), l.path, l.size, l.mtime);
        let mut t = OneDriveTarget::new(d.token().await?, &l.path, l.size, onedrive::session_file(&id)?, self.ctl.clone());
        t.graph = d.graph.clone();
        t.up = self.up.clone();
        t.meter = self.up_meter.clone();
        t.mtime = Some(l.mtime);
        let path = &l.path;
        let progress = |done: u64, total: u64| on(Event::Busy(format!("Gönderiliyor: {path} {}", pct(done, total))));
        match run_transfer(&src, &mut t, gate, CHUNK, progress).await.with_context(|| format!("{path}: gönderilemedi"))? {
            Outcome::Stopped { .. } => return Ok(false),
            Outcome::Completed => {}
        }
        // An edit made during the upload goes on the next pass.
        let md = std::fs::metadata(&src)?;
        if md.len() == l.size && mtime_of(&md) == l.mtime {
            db.set_base(key, &Base { dir: false, size: l.size, mtime: l.mtime, tag: None })?;
        }
        Ok(true)
    }

    /// Downloads into `<name>.<version>.dcpart` next to the file, resuming a
    /// partial one, and swaps it in when complete. `false` = stopped.
    async fn download(
        &self,
        db: &Db,
        key: &str,
        r: &Remote,
        expect: Option<&Local>,
        gate: &mut Gate,
        on: &(dyn Fn(Event) + Send + Sync),
    ) -> Result<bool> {
        use std::hash::{Hash, Hasher};
        let dest = self.local.join(&r.path);
        let dir = dest.parent().context("no parent")?;
        std::fs::create_dir_all(dir)?;
        let mut h = std::hash::DefaultHasher::new();
        (&r.id, &r.tag).hash(&mut h);
        let name = dest.file_name().unwrap().to_string_lossy();
        // shortcut: a part of an older version stays behind; sweep stale .dcpart files if they pile up.
        let part = dir.join(format!("{name}.{:08x}.dcpart", h.finish() as u32));

        'request: loop {
            if gate.checkpoint().await.is_err() {
                return Ok(false);
            }
            let have = tokio::fs::metadata(&part).await.map_or(0, |m| m.len());
            let mut f = tokio::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&part).await?;
            if r.size == 0 || have == r.size {
                break;
            }
            let from = if have > r.size { 0 } else { have };
            let mut resp = match &self.drive {
                Cloud::OneDrive(d) => {
                    let (url, range) = (format!("{}/me/drive/items/{}/content", d.graph, r.id), format!("bytes={from}-"));
                    d.call(|h, t| h.get(&url).bearer_auth(t).header("Range", &range)).await?
                }
                Cloud::ICloud(c) => c.content(&r.id, from, None).await?,
            };
            let mut done = match resp.status() {
                StatusCode::PARTIAL_CONTENT if have < r.size => {
                    f.seek(std::io::SeekFrom::Start(have)).await?;
                    have
                }
                StatusCode::OK | StatusCode::PARTIAL_CONTENT => {
                    f.set_len(0).await?;
                    0
                }
                s => bail!("{}: indirilemedi ({s})", r.path),
            };
            loop {
                tokio::select! {
                    chunk = resp.chunk() => match chunk.with_context(|| format!("{}: indirme kesildi", r.path))? {
                        Some(b) => {
                            self.down.take(b.len()).await;
                            f.write_all(&b).await?;
                            self.down_meter.add(b.len());
                            done += b.len() as u64;
                            on(Event::Busy(format!("İndiriliyor: {} {}", r.path, pct(done, r.size))));
                        }
                        None => {
                            f.flush().await?; // tokio writes in the background until flushed
                            break 'request;
                        }
                    },
                    // Pause/stop: drop the connection now; resume asks for the rest.
                    _ = gate.interrupted() => {
                        f.flush().await?;
                        continue 'request;
                    }
                }
            }
        }
        let len = std::fs::metadata(&part)?.len();
        if len != r.size {
            bail!("{}: eksik indi ({len} / {} bayt), sonraki eşitlemede sürecek", r.path, r.size);
        }
        if let Ok(md) = std::fs::metadata(&dest) {
            let same = expect.is_some_and(|l| !l.dir && md.len() == l.size && mtime_of(&md) == l.mtime);
            if !same {
                bail!("{}: bu sırada bu bilgisayarda değişti; sonraki eşitlemede ikisi de korunacak", r.path);
            }
        }
        let when = UNIX_EPOCH + Duration::from_secs(r.mtime.max(0) as u64);
        std::fs::File::options().write(true).open(&part)?.set_times(std::fs::FileTimes::new().set_modified(when))?;
        std::fs::rename(&part, &dest).with_context(|| format!("{}: yerine konamadı (dosya açık olabilir)", r.path))?;
        db.set_base(key, &Base { dir: false, size: r.size, mtime: r.mtime, tag: Some(r.tag.clone()) })?;
        Ok(true)
    }
}

fn pct(done: u64, total: u64) -> String {
    if total == 0 { "%100".into() } else { format!("%{}", done * 100 / total) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn damaged_state_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("onedrive.db");
        std::fs::write(&path, vec![0x55u8; 8192]).unwrap();
        let db = super::Db::open(&path).unwrap();
        assert!(db.base().unwrap().is_empty());
        assert!(dir.path().join("onedrive.db.bozuk").exists());
    }

    use super::*;

    /// Syncs every folder these tests use.
    fn all() -> Scope {
        Scope::new(["docs", "old", "keep", "box"].map(|f| (f, true)), true)
    }

    fn l(path: &str, size: u64, mtime: i64) -> (String, Local) {
        (path.to_lowercase(), Local { path: path.into(), dir: false, size, mtime, offline: false })
    }
    fn ld(path: &str) -> (String, Local) {
        (path.to_lowercase(), Local { path: path.into(), dir: true, size: 0, mtime: 0, offline: false })
    }
    fn r(path: &str, size: u64, tag: &str) -> (String, Remote) {
        let rem = Remote { id: format!("id-{path}"), path: path.into(), dir: false, size, tag: tag.into(), mtime: 100 };
        (path.to_lowercase(), rem)
    }
    fn rd(path: &str) -> (String, Remote) {
        let rem = Remote { id: format!("id-{path}"), path: path.into(), dir: true, size: 0, tag: String::new(), mtime: 0 };
        (path.to_lowercase(), rem)
    }
    fn b(path: &str, size: u64, mtime: i64, tag: Option<&str>) -> (String, Base) {
        (path.to_lowercase(), Base { dir: false, size, mtime, tag: tag.map(Into::into) })
    }
    fn names(acts: &[(String, Act)]) -> Vec<String> {
        acts.iter()
            .map(|(k, a)| {
                let kind = format!("{a:?}");
                format!("{} {k}", &kind[..kind.find('(').unwrap_or(kind.len())])
            })
            .collect()
    }

    #[test]
    fn decisions() {
        let local = HashMap::from([
            l("Docs/same.txt", 5, 100),
            l("Docs/edited.txt", 9, 200),   // changed here
            l("Docs/remote-edit.txt", 5, 100),
            l("Docs/both.txt", 7, 300),     // changed on both sides
            l("Docs/new-here.txt", 1, 1),
            l("Docs/gone-there.txt", 5, 100),
            ld("Docs/emptydir"),
        ]);
        let remote = HashMap::from([
            r("Docs/same.txt", 5, "t"),
            r("Docs/edited.txt", 5, "t"),
            r("Docs/remote-edit.txt", 6, "t2"),
            r("Docs/both.txt", 8, "t2"),
            r("Docs/new-there.txt", 3, "n"),
            r("Docs/gone-here.txt", 5, "t"),
        ]);
        let base = HashMap::from([
            b("Docs/same.txt", 5, 100, Some("t")),
            b("Docs/edited.txt", 5, 100, Some("t")),
            b("Docs/remote-edit.txt", 5, 100, Some("t")),
            b("Docs/both.txt", 5, 100, Some("t")),
            b("Docs/gone-there.txt", 5, 100, Some("t")),
            b("Docs/gone-here.txt", 5, 100, Some("t")),
        ]);
        let mut got = names(&plan(&local, &remote, &base, &all()));
        got.sort();
        assert_eq!(
            got,
            [
                "Conflict docs/both.txt",
                "DelLocal docs/gone-there.txt",
                "DelRemote docs/gone-here.txt",
                "Download docs/new-there.txt",
                "Download docs/remote-edit.txt",
                "MkRemote docs/emptydir",
                "Upload docs/edited.txt",
                "Upload docs/new-here.txt",
            ]
        );
    }

    #[test]
    fn upload_adopts_the_tag_and_same_file_is_not_a_conflict() {
        // Right after an upload the tag is unknown; the next delta fills it in.
        let local = HashMap::from([l("a.txt", 5, 100), l("b.txt", 4, 50)]);
        let remote = HashMap::from([r("a.txt", 5, "new"), r("b.txt", 4, "x")]);
        let mut remote_b = remote["b.txt"].clone();
        remote_b.mtime = 50;
        let remote = HashMap::from([("a.txt".to_string(), remote["a.txt"].clone()), ("b.txt".to_string(), remote_b)]);
        let base = HashMap::from([b("a.txt", 5, 100, None)]);
        let acts = plan(&local, &remote, &base, &all());
        assert!(matches!(&acts[0].1, Act::Record(Base { tag: Some(t), .. }) if t == "new"));
        // b.txt exists on both sides with equal size and time: just recorded.
        assert!(matches!(&acts[1].1, Act::Record(Base { tag: Some(t), .. }) if t == "x"));
        assert_eq!(acts.len(), 2);
    }

    #[test]
    fn deleting_a_partly_synced_folder_spares_what_is_not_synced() {
        // Only Arlode/Tasarım is synced; Arlode itself also holds unsynced files on OneDrive.
        let scope = Scope::new([("Arlode/Tasarım", true)], false);
        let base = HashMap::from([("arlode".to_string(), DIR), ("arlode/tasarım".to_string(), DIR), b("arlode/tasarım/a.txt", 1, 1, Some("t"))]);
        let remote = HashMap::from([rd("arlode"), rd("arlode/tasarım"), r("arlode/tasarım/a.txt", 1, "t")]);
        let mut got = names(&plan(&HashMap::new(), &remote, &base, &scope));
        got.sort();
        assert_eq!(got, ["DelRemote arlode/tasarım", "Forget arlode"]);
    }

    #[test]
    fn deleted_folder_goes_in_one_call_unless_something_inside_survives() {
        let base = HashMap::from([
            ("old".to_string(), DIR),
            b("old/a.txt", 1, 1, Some("t")),
            ("keep".to_string(), DIR),
            b("keep/a.txt", 1, 1, Some("t")),
        ]);
        let remote = HashMap::from([rd("old"), r("old/a.txt", 1, "t"), rd("keep"), r("keep/a.txt", 1, "t"), r("keep/new.txt", 2, "n")]);
        let local = HashMap::new(); // both folders deleted here
        let mut got = names(&plan(&local, &remote, &base, &all()));
        got.sort();
        // "keep" got a new file on OneDrive: it stays and the new file comes down.
        assert_eq!(got, ["DelRemote keep/a.txt", "DelRemote old", "Download keep/new.txt"]);
    }

    #[test]
    fn scope_and_conflict_names() {
        let s = Scope::new([("Docs", true)], false);
        assert!(s.contains("docs", true) && s.contains("Docs/x/y.txt", false));
        assert!(!s.contains("readme.txt", false) && !s.contains("Other/a", false));
        assert!(Scope::new(Vec::<(String, bool)>::new(), true).contains("readme.txt", false));
        // A root file can have its own setting, over the one for all root files.
        let s = Scope::new([("Notlar.txt", Want::On), ("büyük.iso", Want::Off), ("Kitap.pdf", Want::OnDemand)], Want::On);
        assert!(s.contains("notlar.txt", false) && !s.contains("Büyük.iso", false) && s.contains("diğer.txt", false));
        assert!(s.on_demand("Kitap.pdf") && !s.on_demand("Notlar.txt"));
        assert!(Scope::new([("tek.txt", true)], false).contains("tek.txt", false));
        // "İsteğe bağlı" is synced too, as placeholders.
        let s = Scope::new([("Arşiv", Want::OnDemand), ("Arşiv/Güncel", Want::On)], Want::OnDemand);
        assert!(s.contains("Arşiv/eski.zip", false) && s.on_demand("Arşiv/eski.zip") && !s.on_demand("Arşiv/Güncel/a.txt"));
        assert!(s.on_demand("readme.txt") && s.whole("Arşiv") && s.uses_on_demand());
        assert!(!Scope::new([("Docs", true)], false).uses_on_demand());
        // Deepest rule wins; a folder holding a selected subfolder is a way there only.
        let s = Scope::new([("Arlode", false), ("Arlode/Tasarım", true), ("Projeler", true), ("Projeler/Büyük", false)], false);
        assert!(s.contains("arlode", true) && !s.contains("Arlode/notlar.txt", false) && !s.contains("Arlode/Diğer", true));
        assert!(s.contains("Arlode/Tasarım/çizim.dwg", false) && s.contains("ARLODE/Tasarım", true));
        assert!(s.contains("Projeler/a.txt", false) && !s.contains("Projeler/Büyük/b.bin", false) && s.contains("Projeler/Büyükler", false));
        assert!(s.whole("Arlode/Tasarım") && !s.whole("Arlode") && !s.whole("Projeler"));
        let c = conflict_name("Docs/rapor.v2.docx");
        assert!(c.starts_with("Docs/rapor.v2 (çakışma ") && c.ends_with(").docx"), "{c}");
        assert!(conflict_name(".env").starts_with(".env (çakışma "));
    }
}
