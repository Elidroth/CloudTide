//! Two-way sync against a fake OneDrive that keeps a real file tree.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sync_core::SyncControl;
use sync_core::limit::{Meter, RateLimit};
use sync_core::ondemand;
use sync_core::sync::{Drive, Job, Report, Scope, Want};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate, matchers::any};

struct Item {
    parent: String,
    name: String,
    dir: bool,
    data: Vec<u8>,
    ver: u32,
    mtime: i64,
}

#[derive(Default)]
struct State {
    items: BTreeMap<String, Item>,
    gone: Vec<String>,
    next: u32,
    sessions: BTreeMap<String, (String, Vec<u8>, i64)>,
    /// "upload x", "download x", "delete x", "mkdir x"
    calls: Vec<String>,
}

impl State {
    fn path(&self, id: &str) -> String {
        let mut names = vec![];
        let mut cur = id;
        while cur != "root" {
            let it = &self.items[cur];
            names.push(it.name.clone());
            cur = &it.parent;
        }
        names.reverse();
        names.join("/")
    }

    fn find(&self, path: &str) -> Option<String> {
        if path.is_empty() {
            return Some("root".into());
        }
        self.items.keys().find(|id| *id != "root" && self.path(id).eq_ignore_ascii_case(path)).cloned()
    }

    fn new_id(&mut self) -> String {
        self.next += 1;
        format!("i{}", self.next)
    }

    fn dir(&mut self, path: &str) -> String {
        if let Some(id) = self.find(path) {
            return id;
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = self.dir(parent);
        let id = self.new_id();
        self.items.insert(id.clone(), Item { parent, name: name.into(), dir: true, data: vec![], ver: 1, mtime: 0 });
        id
    }

    fn put(&mut self, path: &str, data: &[u8], mtime: i64) {
        if let Some(id) = self.find(path) {
            let it = self.items.get_mut(&id).unwrap();
            it.data = data.to_vec();
            it.ver += 1;
            it.mtime = mtime;
            return;
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = self.dir(parent);
        let id = self.new_id();
        self.items.insert(id, Item { parent, name: name.into(), dir: false, data: data.to_vec(), ver: 1, mtime });
    }

    fn get(&self, path: &str) -> Option<&Item> {
        self.find(path).map(|id| &self.items[&id])
    }

    fn remove(&mut self, id: &str) {
        let kids: Vec<String> = self.items.iter().filter(|(_, i)| i.parent == id).map(|(k, _)| k.clone()).collect();
        for k in kids {
            self.remove(&k);
        }
        self.items.remove(id);
        self.gone.push(id.into());
    }

    fn json(&self, id: &str) -> serde_json::Value {
        let it = &self.items[id];
        let when = chrono::DateTime::from_timestamp(it.mtime, 0).unwrap().to_rfc3339();
        let mut v = serde_json::json!({
            "id": id, "name": it.name, "parentReference": { "id": it.parent },
            "size": it.data.len(), "fileSystemInfo": { "lastModifiedDateTime": when },
        });
        if it.dir {
            v["folder"] = serde_json::json!({});
        } else {
            v["file"] = serde_json::json!({ "hashes": { "quickXorHash": format!("{id}-v{}", it.ver) } });
        }
        v
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[derive(Clone)]
struct Fake {
    s: Arc<Mutex<State>>,
    uri: Arc<Mutex<String>>,
}

impl Respond for Fake {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let uri = self.uri.lock().unwrap().clone();
        let mut s = self.s.lock().unwrap();
        let path = decode(req.url.path());
        let m = req.method.as_str();
        let json = |code: u16, v: serde_json::Value| ResponseTemplate::new(code).set_body_json(v);

        if m == "GET" && path == "/v1.0/me/drive/root/delta" {
            // Three items per page, to exercise paging.
            let skip: usize = req.url.query_pairs().find(|(k, _)| k == "skip").map_or(0, |(_, v)| v.parse().unwrap());
            let mut all: Vec<serde_json::Value> = vec![serde_json::json!({ "id": "root", "root": {}, "folder": {} })];
            all.extend(s.items.keys().filter(|k| *k != "root").map(|k| s.json(k)));
            all.extend(s.gone.iter().map(|id| serde_json::json!({ "id": id, "deleted": {} })));
            let page: Vec<_> = all.iter().skip(skip).take(3).cloned().collect();
            let mut body = serde_json::json!({ "value": page });
            if skip + 3 < all.len() {
                body["@odata.nextLink"] = format!("{uri}/v1.0/me/drive/root/delta?skip={}", skip + 3).into();
            } else {
                body["@odata.deltaLink"] = format!("{uri}/v1.0/me/drive/root/delta?token=1").into();
            }
            return json(200, body);
        }
        if m == "POST" && path.ends_with(":/createUploadSession") {
            let p = path.trim_start_matches("/v1.0/me/drive/root:/").trim_end_matches(":/createUploadSession").to_string();
            let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
            let when = body["item"]["fileSystemInfo"]["lastModifiedDateTime"].as_str().unwrap();
            let mtime = chrono::DateTime::parse_from_rfc3339(when).unwrap().timestamp();
            let id = s.new_id();
            s.sessions.insert(id.clone(), (p, vec![], mtime));
            return json(200, serde_json::json!({ "uploadUrl": format!("{uri}/upload/{id}") }));
        }
        if let Some(sid) = path.strip_prefix("/upload/") {
            let have = s.sessions.get(sid).map_or(0, |x| x.1.len());
            if m == "GET" {
                return json(200, serde_json::json!({ "nextExpectedRanges": [format!("{have}-")] }));
            }
            let range = req.headers.get("content-range").unwrap().to_str().unwrap().to_string();
            let (span, total) = range.trim_start_matches("bytes ").split_once('/').unwrap();
            let start: usize = span.split('-').next().unwrap().parse().unwrap();
            assert_eq!(start, have, "chunk out of order");
            let sess = s.sessions.get_mut(sid).unwrap();
            sess.1.extend_from_slice(&req.body);
            if sess.1.len() == total.parse::<usize>().unwrap() {
                let (p, data, mtime) = s.sessions.remove(sid).unwrap();
                s.calls.push(format!("upload {p}"));
                s.put(&p, &data, mtime);
                return json(201, serde_json::json!({}));
            }
            return json(202, serde_json::json!({ "nextExpectedRanges": [format!("{}-", sess.1.len())] }));
        }
        if let Some(rest) = path.strip_prefix("/v1.0/me/drive/items/") {
            if let Some(id) = rest.strip_suffix("/content") {
                let Some(it) = s.items.get(id) else { return ResponseTemplate::new(404) };
                let data = it.data.clone();
                let p = s.path(id);
                s.calls.push(format!("download {p}"));
                // "bytes=from-" or "bytes=from-to"
                let (from, to) = req.headers.get("range").map_or((0, None), |r| {
                    let (a, b) = r.to_str().unwrap().trim_start_matches("bytes=").split_once('-').unwrap();
                    (a.parse::<usize>().unwrap(), b.parse::<usize>().ok())
                });
                return if from > 0 || to.is_some() {
                    let end = to.map_or(data.len(), |t| (t + 1).min(data.len()));
                    ResponseTemplate::new(206).set_body_bytes(data[from..end].to_vec())
                } else {
                    ResponseTemplate::new(200).set_body_bytes(data)
                };
            }
            if m == "DELETE" {
                if !s.items.contains_key(rest) {
                    return ResponseTemplate::new(404);
                }
                let p = s.path(rest);
                s.calls.push(format!("delete {p}"));
                s.remove(rest);
                return ResponseTemplate::new(204);
            }
        }
        if m == "POST" && path.ends_with("/children") {
            let parent = path.trim_start_matches("/v1.0/me/drive/root").trim_end_matches("/children");
            let parent = parent.trim_start_matches(":/").trim_end_matches(':');
            let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
            let full = if parent.is_empty() { body["name"].as_str().unwrap().to_string() } else { format!("{parent}/{}", body["name"].as_str().unwrap()) };
            if s.find(&full).is_some() {
                return ResponseTemplate::new(409);
            }
            s.calls.push(format!("mkdir {full}"));
            s.dir(&full);
            return json(201, serde_json::json!({}));
        }
        panic!("unexpected {m} {path}");
    }
}

async fn fake() -> (MockServer, Fake) {
    let server = MockServer::start().await;
    let f = Fake { s: Arc::default(), uri: Arc::new(Mutex::new(server.uri())) };
    Mock::given(any()).respond_with(f.clone()).mount(&server).await;
    (server, f)
}

fn job(server: &MockServer, local: &Path, db: &Path, ctl: SyncControl) -> Job {
    Job {
        drive: Drive::fixed(&format!("{}/v1.0", server.uri()), "token").into(),
        local: local.into(),
        db: db.into(),
        scope: Scope::new([("Docs", true)], false),
        ctl,
        up: RateLimit::new(0),
        down: RateLimit::new(0),
        up_meter: Meter::default(),
        down_meter: Meter::default(),
        delete_ok: Vec::new(),
        refetch: Vec::new(),
    }
}

fn write(p: &Path, data: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

async fn run(j: &Job) -> Report {
    let errors = Mutex::new(Vec::new());
    let last = Mutex::new(None);
    let on = |e: sync_core::sync::Event| match e {
        sync_core::sync::Event::Failed(m) => errors.lock().unwrap().push(m),
        sync_core::sync::Event::Progress(p) => *last.lock().unwrap() = Some(p),
        _ => {}
    };
    let r = j.run(&on).await.unwrap();
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    // A finished pass has moved every file and byte it planned, and counted each transfer once.
    if let (Some(p), false) = (*last.lock().unwrap(), r.stopped) {
        assert_eq!((p.done_files, p.done_bytes), (p.files, p.bytes), "{p:?}");
        assert_eq!(p.files as usize, r.downloaded + r.uploaded + r.conflicts, "{p:?} {r:?}");
    }
    r
}

#[tokio::test]
async fn two_way_sync_with_deletes_and_conflicts() {
    let (server, f) = fake().await;
    {
        let mut s = f.s.lock().unwrap();
        s.put("Docs/a.txt", b"remote a", 1_700_000_000);
        s.put("Docs/sub/b.txt", b"bbb", 1_700_000_100);
        s.put("Docs/çok boşluk #1.txt", b"x", 1_700_000_200);
        s.put("Other/c.txt", b"not selected", 1_700_000_000);
        s.put("root.txt", b"root file", 1_700_000_000);
    }
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("OneDrive");
    write(&local.join("Docs/local.txt"), "local");
    std::fs::create_dir_all(local.join("Docs/emptydir")).unwrap();
    let mut j = job(&server, &local, &dir.path().join("state.db"), SyncControl::new());

    // First pass: both sides fill in; unselected folders stay out.
    let r = run(&j).await;
    assert_eq!((r.downloaded, r.uploaded, r.conflicts), (3, 1, 0), "{r:?}");
    assert_eq!(read(&local.join("Docs/a.txt")), "remote a");
    assert_eq!(read(&local.join("Docs/sub/b.txt")), "bbb");
    assert_eq!(read(&local.join("Docs/çok boşluk #1.txt")), "x");
    assert!(!local.join("Other").exists() && !local.join("root.txt").exists());
    let mtime = std::fs::metadata(local.join("Docs/a.txt")).unwrap().modified().unwrap();
    assert_eq!(mtime.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1_700_000_000);
    {
        let s = f.s.lock().unwrap();
        assert_eq!(s.get("Docs/local.txt").unwrap().data, b"local");
        assert!(s.get("Docs/emptydir").unwrap().dir);
    }

    // Nothing changed: nothing moves.
    let calls = f.s.lock().unwrap().calls.len();
    assert_eq!(run(&j).await, Report::default());
    assert_eq!(f.s.lock().unwrap().calls.len(), calls);

    // Delete here, edit there, edit the same file on both sides.
    std::fs::remove_file(local.join("Docs/a.txt")).unwrap();
    f.s.lock().unwrap().put("Docs/sub/b.txt", b"bbb v2", 1_700_000_500);
    f.s.lock().unwrap().put("Docs/local.txt", b"edited on OneDrive", 1_700_000_600);
    write(&local.join("Docs/local.txt"), "edited here");
    let r = run(&j).await;
    // The local delete waits for the user; nothing comes back meanwhile.
    assert_eq!((r.deleted_remote, r.downloaded, r.uploaded, r.conflicts), (0, 1, 0, 1), "{r:?}");
    assert_eq!(r.ask_delete, ["Docs/a.txt"]);
    assert!(f.s.lock().unwrap().get("Docs/a.txt").is_some() && !local.join("Docs/a.txt").exists());
    assert_eq!(run(&j).await.ask_delete, ["Docs/a.txt"], "still asked on the next pass");

    // "Delete only here, keep it": the cloud copy comes back.
    j.refetch = vec!["Docs/a.txt".into()];
    let r = run(&j).await;
    assert_eq!((r.downloaded, r.ask_delete.len()), (1, 0), "{r:?}");
    assert_eq!(read(&local.join("Docs/a.txt")), "remote a");
    j.refetch.clear();

    // "Delete in both places".
    std::fs::remove_file(local.join("Docs/a.txt")).unwrap();
    j.delete_ok = vec!["Docs/a.txt".into()];
    let r = run(&j).await;
    assert_eq!((r.deleted_remote, r.ask_delete.len()), (1, 0), "{r:?}");
    assert!(f.s.lock().unwrap().get("Docs/a.txt").is_none());
    assert_eq!(read(&local.join("Docs/sub/b.txt")), "bbb v2");
    assert_eq!(read(&local.join("Docs/local.txt")), "edited on OneDrive");
    let copy = std::fs::read_dir(local.join("Docs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .find(|n| n.starts_with("local (çakışma "))
        .expect("conflict copy");
    assert_eq!(read(&local.join("Docs").join(&copy)), "edited here");
    assert_eq!(f.s.lock().unwrap().get(&format!("Docs/{copy}")).unwrap().data, b"edited here");

    // Deleted on OneDrive: goes to the recycle bin here.
    let id = f.s.lock().unwrap().find("Docs/sub").unwrap();
    f.s.lock().unwrap().remove(&id);
    let r = run(&j).await;
    assert_eq!(r.deleted_local, 1, "{r:?}");
    assert!(!local.join("Docs/sub").exists());

    assert_eq!(run(&j).await, Report::default());
}

#[tokio::test]
async fn pause_holds_the_pass_and_missing_local_folder_stops_it() {
    let (server, f) = fake().await;
    f.s.lock().unwrap().put("Docs/a.txt", b"aaa", 1_700_000_000);
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("OneDrive");
    let ctl = SyncControl::new();
    let j = job(&server, &local, &dir.path().join("state.db"), ctl.clone());

    ctl.pause();
    let task = tokio::spawn(async move {
        let r = run(&j).await;
        (j, r)
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(f.s.lock().unwrap().calls.is_empty(), "nothing may move while paused");
    assert!(!task.is_finished());
    ctl.resume();
    let (j, r) = task.await.unwrap();
    assert_eq!(r.downloaded, 1);

    // The local folder vanished (unplugged disk): refuse instead of
    // deleting everything on OneDrive.
    std::fs::remove_dir_all(&local).unwrap();
    let err = j.run(&|_| {}).await.unwrap_err();
    assert!(err.to_string().contains("Yerel klasör bulunamadı"), "{err}");
    assert!(f.s.lock().unwrap().get("Docs/a.txt").is_some());
}

#[tokio::test]
async fn a_new_empty_local_folder_downloads_again_instead_of_deleting() {
    let (server, f) = fake().await;
    f.s.lock().unwrap().put("Docs/a.txt", b"aaa", 1_700_000_000);
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("state.db");
    assert_eq!(run(&job(&server, &dir.path().join("Old"), &db, SyncControl::new())).await.downloaded, 1);

    // The user deleted the old folder and points the account at a new, empty one.
    let new = dir.path().join("New");
    std::fs::create_dir_all(&new).unwrap();
    let r = run(&job(&server, &new, &db, SyncControl::new())).await;
    assert_eq!((r.downloaded, r.deleted_remote), (1, 0), "{r:?}");
    assert!(f.s.lock().unwrap().get("Docs/a.txt").is_some());
    assert_eq!(read(&new.join("Docs/a.txt")), "aaa");
}

/// Reads a file from another process, the way Explorer or an app would.
/// The paths go through the environment: it keeps Turkish letters intact.
fn read_elsewhere(p: &Path) -> Vec<u8> {
    let copy = p.with_extension("copy");
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", "Copy-Item -LiteralPath $env:SRC -Destination $env:DST"])
        .env("SRC", p)
        .env("DST", &copy)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let data = std::fs::read(&copy).unwrap();
    std::fs::remove_file(&copy).unwrap();
    data
}

fn offline(p: &Path) -> bool {
    ondemand::is_offline(&std::fs::metadata(p).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn on_demand_files_download_when_opened() {
    let (server, f) = fake().await;
    // Over one 1 MiB piece and not 4 KiB aligned, to cover the piece writes.
    let big: Vec<u8> = (0..3 * 1024 * 1024 + 123).map(|i| (i % 251) as u8).collect();
    {
        let mut s = f.s.lock().unwrap();
        s.put("Arşiv/eski rapor.txt", b"eski rapor", 1_600_000_000);
        s.put("Arşiv/büyük.bin", &big, 1_600_000_050);
        s.put("Arşiv/Güncel/plan.txt", b"plan", 1_600_000_100);
    }
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("OneDrive");
    let account = format!("test-{}", std::process::id());
    // Unregisters even when an assert fails, so no test cloud folder stays behind.
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Err(e) = ondemand::unregister(&self.0) {
                eprintln!("test cloud folder left registered: {e:#}");
            }
        }
    }
    let _cleanup = Cleanup(account.clone());
    let graph = format!("{}/v1.0", server.uri());
    let provider = ondemand::attach(&local, &account, Drive::fixed(&graph, "token").into(), RateLimit::new(0), Meter::default()).unwrap();
    let mut j = job(&server, &local, &dir.path().join("state.db"), SyncControl::new());
    j.scope = Scope::new([("Arşiv", Want::OnDemand), ("Arşiv/Güncel", Want::On)], false);

    // "İsteğe bağlı" files appear with their size and date, but nothing comes down;
    // the subfolder set to "Açık" downloads as usual.
    let r = run(&j).await;
    assert_eq!(r.downloaded, 1, "{r:?}");
    let (rapor, buyuk, plan) = (local.join("Arşiv/eski rapor.txt"), local.join("Arşiv/büyük.bin"), local.join("Arşiv/Güncel/plan.txt"));
    assert!(offline(&rapor) && offline(&buyuk) && !offline(&plan));
    assert_eq!(std::fs::metadata(&buyuk).unwrap().len(), big.len() as u64);
    let mtime = std::fs::metadata(&rapor).unwrap().modified().unwrap();
    assert_eq!(mtime.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1_600_000_000);
    assert_eq!(f.s.lock().unwrap().calls.iter().filter(|c| c.starts_with("download")).count(), 1);

    // Opening them downloads them.
    let (a, b) = (rapor.clone(), buyuk.clone());
    let (got_a, got_b) = tokio::task::spawn_blocking(move || (read_elsewhere(&a), read_elsewhere(&b))).await.unwrap();
    assert_eq!(got_a, b"eski rapor");
    assert!(got_b == big, "büyük.bin came back different ({} bytes)", got_b.len());
    assert!(!offline(&rapor));

    // An opened file is not uploaded or freed again: nothing to do.
    assert_eq!(run(&j).await, Report::default());

    // "Güncel" turns "İsteğe bağlı": its downloaded file becomes a placeholder.
    j.scope = Scope::new([("Arşiv", Want::OnDemand)], false);
    run(&j).await;
    assert!(offline(&plan));
    assert_eq!(std::fs::metadata(&plan).unwrap().len(), 4);

    // Back to "Açık": it downloads again, through the normal (pausable) download.
    j.scope = Scope::new([("Arşiv", Want::OnDemand), ("Arşiv/Güncel", Want::On)], false);
    let r = run(&j).await;
    assert_eq!(r.downloaded, 1, "{r:?}");
    assert!(!offline(&plan));
    assert_eq!(read(&plan), "plan");

    drop(provider);
}
