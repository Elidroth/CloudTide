use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use sync_core::local::LocalFolderTarget;
use sync_core::{ChunkTarget, Outcome, SyncControl, run_transfer};

/// Local target with a per-chunk delay, standing in for a slow network.
struct Slow {
    inner: LocalFolderTarget,
    delay: Duration,
    bytes_sent: Arc<AtomicU64>,
}

impl ChunkTarget for Slow {
    async fn committed(&mut self) -> anyhow::Result<u64> {
        self.inner.committed().await
    }
    async fn reset(&mut self) -> anyhow::Result<()> {
        self.inner.reset().await
    }
    async fn put_chunk(&mut self, offset: u64, data: &[u8]) -> anyhow::Result<()> {
        tokio::time::sleep(self.delay).await;
        self.inner.put_chunk(offset, data).await?;
        self.bytes_sent.fetch_add(data.len() as u64, Ordering::SeqCst);
        Ok(())
    }
    async fn finish(&mut self) -> anyhow::Result<()> {
        self.inner.finish().await
    }
}

const CHUNK: usize = 64 * 1024;

fn setup(len: usize) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
    let src = dir.path().join("src.bin");
    std::fs::write(&src, &data).unwrap();
    let dest = dir.path().join("iCloudDrive").join("dest.bin");
    (dir, src, dest, data)
}

fn slow(dest: &std::path::Path, ms: u64) -> (Slow, Arc<AtomicU64>) {
    let sent = Arc::new(AtomicU64::new(0));
    let t = Slow {
        inner: LocalFolderTarget::new(dest),
        delay: Duration::from_millis(ms),
        bytes_sent: sent.clone(),
    };
    (t, sent)
}

#[tokio::test]
async fn pause_freezes_progress_and_resume_completes() {
    let (_d, src, dest, data) = setup(40 * CHUNK);
    let (mut target, sent) = slow(&dest, 10);
    let ctl = SyncControl::new();
    let mut gate = ctl.gate();

    let task = {
        let src = src.clone();
        tokio::spawn(async move {
            run_transfer(&src, &mut target, &mut gate, CHUNK, |_, _| {}).await
        })
    };

    tokio::time::sleep(Duration::from_millis(80)).await;
    ctl.pause();
    tokio::time::sleep(Duration::from_millis(30)).await; // let an aborted chunk settle
    let frozen = sent.load(Ordering::SeqCst);
    assert!(frozen > 0 && frozen < data.len() as u64, "paused mid-way, got {frozen}");

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sent.load(Ordering::SeqCst), frozen, "nothing moves while paused");

    ctl.resume();
    assert_eq!(task.await.unwrap().unwrap(), Outcome::Completed);
    assert_eq!(std::fs::read(&dest).unwrap(), data);
}

#[tokio::test]
async fn stop_then_new_run_continues_where_it_left_off() {
    let (_d, src, dest, data) = setup(40 * CHUNK);

    // Run 1: stopped part-way (as if the app was closed).
    let (mut t1, sent1) = slow(&dest, 10);
    let ctl = SyncControl::new();
    let mut gate = ctl.gate();
    let src1 = src.clone();
    let task = tokio::spawn(async move {
        run_transfer(&src1, &mut t1, &mut gate, CHUNK, |_, _| {}).await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    ctl.stop();
    let Outcome::Stopped { at } = task.await.unwrap().unwrap() else {
        panic!("expected Stopped");
    };
    assert!(at > 0 && at < data.len() as u64);
    assert!(!dest.exists(), "half file must not be visible to the cloud");

    // Run 2: fresh control, same target on disk.
    let (mut t2, sent2) = slow(&dest, 0);
    let ctl2 = SyncControl::new();
    let out = run_transfer(&src, &mut t2, &mut ctl2.gate(), CHUNK, |_, _| {}).await.unwrap();
    assert_eq!(out, Outcome::Completed);
    assert_eq!(std::fs::read(&dest).unwrap(), data);

    let total = sent1.load(Ordering::SeqCst) + sent2.load(Ordering::SeqCst);
    assert!(total <= data.len() as u64 + CHUNK as u64, "resumed, not restarted: {total}");
}

#[tokio::test]
async fn pause_cuts_a_long_in_flight_chunk_immediately() {
    let (_d, src, dest, _) = setup(4 * CHUNK);
    let (mut target, sent) = slow(&dest, 10_000); // one chunk = 10 s
    let ctl = SyncControl::new();
    let mut gate = ctl.gate();
    let task = tokio::spawn(async move {
        run_transfer(&src, &mut target, &mut gate, CHUNK, |_, _| {}).await
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    let t0 = Instant::now();
    ctl.pause();
    ctl.stop();
    let out = task.await.unwrap().unwrap();
    assert_eq!(out, Outcome::Stopped { at: 0 });
    assert!(t0.elapsed() < Duration::from_millis(500), "took {:?}", t0.elapsed());
    assert_eq!(sent.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn stop_while_paused_returns() {
    let (_d, src, dest, _) = setup(40 * CHUNK);
    let (mut target, _) = slow(&dest, 10);
    let ctl = SyncControl::new();
    let mut gate = ctl.gate();
    let task = tokio::spawn(async move {
        run_transfer(&src, &mut target, &mut gate, CHUNK, |_, _| {}).await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    ctl.pause();
    tokio::time::sleep(Duration::from_millis(50)).await;
    ctl.stop();
    let out = tokio::time::timeout(Duration::from_secs(1), task).await.unwrap().unwrap().unwrap();
    assert!(matches!(out, Outcome::Stopped { .. }));
}
