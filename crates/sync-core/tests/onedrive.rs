//! OneDriveTarget against a fake Graph upload session that keeps the bytes
//! it receives and rejects anything Graph itself would reject.

use std::sync::{Arc, Mutex};
use std::time::Duration;
use sync_core::onedrive::OneDriveTarget;
use sync_core::{Outcome, SyncControl, run_transfer};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

#[derive(Clone, Default)]
struct Fake {
    got: Arc<Mutex<Vec<u8>>>,
    put_bytes: Arc<Mutex<u64>>,
    gets: Arc<Mutex<u32>>,
}

impl Respond for Fake {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        if req.headers.contains_key("authorization") {
            return ResponseTemplate::new(401); // upload URL must be used without a token
        }
        let mut got = self.got.lock().unwrap();
        match req.method.as_str() {
            "GET" => {
                // Real Graph answers 409 while a cut-off chunk is settling.
                let mut gets = self.gets.lock().unwrap();
                *gets += 1;
                if *gets == 1 {
                    return ResponseTemplate::new(409);
                }
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "nextExpectedRanges": [format!("{}-", got.len())] }))
            }
            "PUT" => {
                if req.headers.contains_key("transfer-encoding") || !req.headers.contains_key("content-length") {
                    return ResponseTemplate::new(400); // Graph needs Content-Length, not chunked
                }
                let range = req.headers["content-range"].to_str().unwrap().to_string();
                let (span, total) = range.trim_start_matches("bytes ").split_once('/').unwrap();
                let (start, end) = span.split_once('-').unwrap();
                let (start, end, total): (usize, usize, usize) =
                    (start.parse().unwrap(), end.parse().unwrap(), total.parse().unwrap());
                if start != got.len() || end + 1 - start != req.body.len() {
                    return ResponseTemplate::new(416);
                }
                got.extend_from_slice(&req.body);
                *self.put_bytes.lock().unwrap() += req.body.len() as u64;
                let status = if got.len() == total { 201 } else { 202 };
                ResponseTemplate::new(status).set_delay(Duration::from_millis(15))
            }
            _ => ResponseTemplate::new(204),
        }
    }
}

async fn fake_graph() -> (MockServer, Fake) {
    let server = MockServer::start().await;
    let fake = Fake::default();
    Mock::given(method("POST"))
        .and(path_regex(r"^/me/drive/root:/Docs/a%20b\.bin:/createUploadSession$"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "uploadUrl": format!("{}/upload", server.uri()) })),
        )
        .expect(1) // resuming must reuse the saved session, not open a new one
        .mount(&server)
        .await;
    Mock::given(path("/upload")).respond_with(fake.clone()).mount(&server).await;
    (server, fake)
}

const CHUNK: usize = 64 * 1024;

#[tokio::test]
async fn folders_pages_and_lists_files_too() {
    let server = MockServer::start().await;
    let page2 = format!("{}/page2", server.uri());
    Mock::given(path("/me/drive/root/children"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "value": [{ "name": "Belgeler", "folder": { "childCount": 3 } }, { "name": "not.txt" }],
            "@odata.nextLink": page2,
        })))
        .mount(&server)
        .await;
    Mock::given(path("/page2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "value": [{ "name": "arlode", "folder": {} }],
        })))
        .mount(&server)
        .await;
    let names = sync_core::onedrive::folders(&server.uri(), "tok", "").await.unwrap();
    let n = |s: &str, kids, dir| (s.to_string(), kids, dir);
    assert_eq!(names, [n("arlode", false, true), n("Belgeler", true, true), n("not.txt", false, false)]);
    // A subfolder is listed through its path, '#' kept as part of the name.
    Mock::given(path("/me/drive/root:/Arlode/C%23%20i%C5%9Fler:/children"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "value": [{ "name": "Alt", "folder": { "childCount": 0 } }] })))
        .mount(&server)
        .await;
    let sub = sync_core::onedrive::folders(&server.uri(), "tok", "Arlode/C# işler").await.unwrap();
    assert_eq!(sub, [n("Alt", false, true)]);
}

#[tokio::test]
async fn upload_respects_rate_limit_and_counts_bytes() {
    let (server, fake) = fake_graph().await;
    let dir = tempfile::tempdir().unwrap();
    let data = vec![7u8; 2 * 1024 * 1024];
    let src = dir.path().join("a b.bin");
    std::fs::write(&src, &data).unwrap();
    let ctl = SyncControl::new();
    let mut t = OneDriveTarget::new("tok".into(), "/Docs/a b.bin", data.len() as u64, dir.path().join("s.url"), ctl.clone());
    t.graph = server.uri();
    t.up.set(1024 * 1024); // 1 MiB/s, so 2 MiB needs about a second past the 1 s burst
    let meter = t.meter.clone();
    let t0 = std::time::Instant::now();
    run_transfer(&src, &mut t, &mut ctl.gate(), 1024 * 1024, |_, _| {}).await.unwrap();
    assert!(t0.elapsed() >= Duration::from_millis(900), "too fast: {:?}", t0.elapsed());
    assert_eq!(meter.total(), data.len() as u64);
    assert_eq!(fake.got.lock().unwrap().len(), data.len());
}

#[tokio::test]
async fn stopped_upload_resumes_on_the_same_session() {
    let (server, fake) = fake_graph().await;
    let dir = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..40 * CHUNK + 123).map(|i| (i * 7 % 251) as u8).collect();
    let src = dir.path().join("a b.bin");
    std::fs::write(&src, &data).unwrap();
    let session = dir.path().join("state").join("upload.url");
    let target = |ctl: &SyncControl| {
        let mut t = OneDriveTarget::new("tok".into(), "/Docs/a b.bin", data.len() as u64, session.clone(), ctl.clone());
        t.graph = server.uri();
        t
    };

    // Run 1: stop part-way, as if the app was closed.
    let ctl = SyncControl::new();
    let mut gate = ctl.gate();
    let (mut t1, src1) = (target(&ctl), src.clone());
    let run1 = tokio::spawn(async move { run_transfer(&src1, &mut t1, &mut gate, CHUNK, |_, _| {}).await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    ctl.pause();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let frozen = fake.got.lock().unwrap().len();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.got.lock().unwrap().len(), frozen, "nothing uploads while paused");
    ctl.stop();
    let Outcome::Stopped { at } = run1.await.unwrap().unwrap() else { panic!("expected Stopped") };
    assert!(at > 0 && (at as usize) < data.len(), "stopped mid-way at {at}");
    assert!(session.exists(), "session kept for the next run");

    // Run 2: new target, same session file.
    let ctl2 = SyncControl::new();
    let out = run_transfer(&src, &mut target(&ctl2), &mut ctl2.gate(), CHUNK, |_, _| {})
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);
    assert_eq!(*fake.got.lock().unwrap(), data);
    assert!(!session.exists(), "session file removed when done");
    assert!(*fake.put_bytes.lock().unwrap() <= data.len() as u64, "no byte sent twice");
}
