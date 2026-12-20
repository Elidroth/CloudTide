//! Two-way sync against a fake iCloud Drive that answers like iCloud.com's services.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use serde_json::{Value, json};
use sync_core::SyncControl;
use sync_core::icloud::Client;
use sync_core::limit::{Meter, RateLimit};
use sync_core::sync::{Cloud, Job, Report, Scope};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate, matchers::any};

struct Item {
    parent: String,
    name: String,
    dir: bool,
    data: Vec<u8>,
    etag: u32,
    mtime: i64,
}

#[derive(Default)]
struct State {
    uri: String,
    items: BTreeMap<String, Item>,
    staged: BTreeMap<String, Vec<u8>>,
    next: u32,
    calls: Vec<String>,
}

fn wsid(doc: &str, dir: bool) -> String {
    format!("{}::com.apple.CloudDocs::{doc}", if dir { "FOLDER" } else { "FILE" })
}

fn doc(id: &str) -> String {
    id.rsplit("::").next().unwrap().to_string()
}

impl State {
    fn json(&self, doc: &str) -> Value {
        let it = &self.items[doc];
        // iCloud sends decomposed names and keeps the extension apart.
        let (name, ext) = match it.name.rsplit_once('.') {
            Some((n, e)) if !it.dir => (n.to_string(), e.to_string()),
            _ => (it.name.clone(), String::new()),
        };
        let name: String = unicode_nfd(&name);
        json!({
            "drivewsid": wsid(doc, it.dir), "name": name, "extension": ext,
            "type": if it.dir { "FOLDER" } else { "FILE" }, "size": it.data.len(),
            "etag": format!("e{}", it.etag), "status": "OK",
            "dateModified": chrono::DateTime::from_timestamp(it.mtime, 0).unwrap().to_rfc3339(),
        })
    }

    fn add(&mut self, parent: &str, name: &str, dir: bool, data: &[u8], mtime: i64) -> String {
        self.next += 1;
        let id = format!("d{}", self.next);
        self.items.insert(id.clone(), Item { parent: parent.into(), name: name.into(), dir, data: data.into(), etag: 1, mtime });
        id
    }

    fn find(&self, path: &str) -> Option<String> {
        let mut cur = "root".to_string();
        for part in path.split('/') {
            cur = self.items.iter().find(|(_, it)| it.parent == cur && it.name == part)?.0.clone();
        }
        Some(cur)
    }
}

fn unicode_nfd(s: &str) -> String {
    s.replace('ş', "s\u{0327}")
}

#[derive(Clone)]
struct Fake {
    s: Arc<Mutex<State>>,
}

impl Respond for Fake {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let mut s = self.s.lock().unwrap();
        let path = req.url.path().to_string();
        let body: Value = serde_json::from_slice(&req.body).unwrap_or_default();
        let ok = |v: Value| ResponseTemplate::new(200).set_body_json(v);
        match path.as_str() {
            "/retrieveItemDetailsInFolders" => {
                let out: Vec<Value> = body
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| {
                        let d = doc(f["drivewsid"].as_str().unwrap());
                        let kids: Vec<Value> = s.items.iter().filter(|(_, it)| it.parent == d).map(|(k, _)| s.json(k)).collect();
                        json!({ "drivewsid": wsid(&d, true), "name": "", "type": "FOLDER", "items": kids })
                    })
                    .collect();
                ok(Value::Array(out))
            }
            "/createFolders" => {
                let parent = doc(body["destinationDrivewsId"].as_str().unwrap());
                let name = body["folders"][0]["name"].as_str().unwrap().to_string();
                s.calls.push(format!("mkdir {name}"));
                let id = s.add(&parent, &name, true, b"", 0);
                ok(json!({ "folders": [s.json(&id)] }))
            }
            "/moveItemsToTrash" => {
                let d = doc(body["items"][0]["drivewsid"].as_str().unwrap());
                let name = s.items.remove(&d).map(|it| it.name).unwrap_or_default();
                s.calls.push(format!("trash {name}"));
                ok(json!({ "items": [{ "drivewsid": wsid(&d, false), "status": "OK" }] }))
            }
            "/ws/com.apple.CloudDocs/download/by_id" => {
                let d = req.url.query_pairs().find(|(k, _)| k == "document_id").unwrap().1.to_string();
                ok(json!({ "data_token": { "url": format!("{}/blob/{d}", s.uri) } }))
            }
            "/ws/com.apple.CloudDocs/upload/web" => {
                s.next += 1;
                let n = format!("u{}", s.next);
                ok(json!([{ "url": format!("{}/up/{n}", s.uri), "document_id": n }]))
            }
            "/ws/com.apple.CloudDocs/update/documents" => {
                let receipt = body["data"]["receipt"].as_str().unwrap().to_string();
                let data = s.staged.remove(&receipt).unwrap();
                let parent = body["path"]["starting_document_id"].as_str().unwrap().to_string();
                let name = body["path"]["path"].as_str().unwrap().to_string();
                assert!(s.items.values().all(|it| !(it.parent == parent && it.name == name)), "old file must be trashed first");
                s.calls.push(format!("upload {name}"));
                s.add(&parent, &name, false, &data, body["mtime"].as_i64().unwrap() / 1000);
                ok(json!({ "status": { "status_code": 0 } }))
            }
            p if p.starts_with("/up/") => {
                let n = p.trim_start_matches("/up/").to_string();
                let len = req.body.len();
                s.staged.insert(n.clone(), req.body.clone());
                ok(json!({ "singleFile": { "receipt": n, "size": len, "fileChecksum": "c", "referenceChecksum": "r", "wrappingKey": "w" } }))
            }
            p if p.starts_with("/blob/") => {
                let d = p.trim_start_matches("/blob/");
                let (name, data) = (s.items[d].name.clone(), s.items[d].data.clone());
                s.calls.push(format!("download {name}"));
                let from: usize = req
                    .headers
                    .get("range")
                    .and_then(|r| r.to_str().ok())
                    .and_then(|r| r.trim_start_matches("bytes=").split('-').next()?.parse().ok())
                    .unwrap_or(0);
                if from == 0 {
                    ResponseTemplate::new(200).set_body_bytes(data)
                } else {
                    let len = data.len();
                    ResponseTemplate::new(206)
                        .insert_header("Content-Range", format!("bytes {from}-{}/{len}", len - 1))
                        .set_body_bytes(data[from..].to_vec())
                }
            }
            _ => ResponseTemplate::new(404),
        }
    }
}

async fn fake() -> (MockServer, Fake) {
    let server = MockServer::start().await;
    let f = Fake { s: Arc::default() };
    f.s.lock().unwrap().uri = server.uri();
    Mock::given(any()).respond_with(f.clone()).mount(&server).await;
    (server, f)
}

async fn run(j: &Job) -> Report {
    let errors = Mutex::new(Vec::new());
    let on = |e: sync_core::sync::Event| {
        if let sync_core::sync::Event::Failed(m) = e {
            errors.lock().unwrap().push(m);
        }
    };
    let r = j.run(&on).await.unwrap();
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    r
}

#[tokio::test]
async fn icloud_two_way_sync() {
    let (server, f) = fake().await;
    {
        let mut s = f.s.lock().unwrap();
        let docs = s.add("root", "Docs", true, b"", 0);
        s.add(&docs, "şema.pdf", false, b"remote bytes", 1_700_000_000);
        s.add("root", "Other", true, b"", 0);
    }
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("iCloud");
    std::fs::create_dir_all(local.join("Docs/Alt")).unwrap();
    std::fs::write(local.join("Docs/yeni.txt"), "local new").unwrap();
    std::fs::write(local.join("Docs/Alt/x.txt"), "deep").unwrap();
    let mut job = Job {
        drive: Cloud::ICloud(Arc::new(Client::fixed(&server.uri()))),
        local: local.clone(),
        db: tmp.path().join("state.db"),
        scope: Scope::new([("Docs", true)], false),
        ctl: SyncControl::new(),
        up: RateLimit::new(0),
        down: RateLimit::new(0),
        up_meter: Meter::default(),
        down_meter: Meter::default(),
        delete_ok: Vec::new(),
        refetch: Vec::new(),
    };

    let r = run(&job).await;
    assert_eq!((r.downloaded, r.uploaded), (1, 2), "{r:?}");
    assert_eq!(std::fs::read(local.join("Docs/şema.pdf")).unwrap(), b"remote bytes");
    assert!(!local.join("Other").exists(), "unselected folder stays in the cloud");
    {
        let s = f.s.lock().unwrap();
        assert!(s.find("Docs/yeni.txt").is_some() && s.find("Docs/Alt/x.txt").is_some());
        assert_eq!(s.items[&s.find("Docs/Alt/x.txt").unwrap()].data, b"deep");
        assert!(s.calls.contains(&"mkdir Alt".to_string()));
    }

    // Nothing changed: nothing moves.
    f.s.lock().unwrap().calls.clear();
    assert_eq!(run(&job).await, Report::default());
    assert!(f.s.lock().unwrap().calls.is_empty());

    // An edit replaces the file; a local delete goes to iCloud's trash.
    std::fs::write(local.join("Docs/yeni.txt"), "edited locally").unwrap();
    std::fs::remove_file(local.join("Docs/şema.pdf")).unwrap();
    job.delete_ok = vec!["Docs/şema.pdf".into()];
    let r = run(&job).await;
    assert_eq!((r.uploaded, r.deleted_remote), (1, 1), "{r:?}");
    let s = f.s.lock().unwrap();
    assert_eq!(s.items[&s.find("Docs/yeni.txt").unwrap()].data, b"edited locally");
    assert!(s.find("Docs/şema.pdf").is_none());
    assert!(s.calls.contains(&"trash şema.pdf".to_string()) && s.calls.contains(&"trash yeni.txt".to_string()));
}
