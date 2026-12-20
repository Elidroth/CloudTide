//! Manual check of pause/resume/stop until the GUI exists.
//!   cloudtide <source-file> <dest-file> [--delay-ms N]
//!   cloudtide <source-file> onedrive:<path/in/drive>
//! Type p + Enter to pause, r to resume, s to stop. Run it again after a
//! stop and it continues from where it stopped.

use std::time::Duration;
use sync_core::local::LocalFolderTarget;
use sync_core::onedrive::{self, OneDriveTarget};
use sync_core::{ChunkTarget, Outcome, SyncControl, run_transfer};

struct Delayed<T>(T, Duration);

impl<T: ChunkTarget> ChunkTarget for Delayed<T> {
    async fn committed(&mut self) -> anyhow::Result<u64> {
        self.0.committed().await
    }
    async fn reset(&mut self) -> anyhow::Result<()> {
        self.0.reset().await
    }
    async fn put_chunk(&mut self, offset: u64, data: &[u8]) -> anyhow::Result<()> {
        tokio::time::sleep(self.1).await;
        self.0.put_chunk(offset, data).await
    }
    async fn finish(&mut self) -> anyhow::Result<()> {
        self.0.finish().await
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (src, dest) = match (args.get(1), args.get(2)) {
        (Some(s), Some(d)) => (s.clone(), d.clone()),
        _ => anyhow::bail!("usage: cloudtide <source-file> <dest-file> [--delay-ms N]"),
    };
    let delay = args
        .iter()
        .position(|a| a == "--delay-ms")
        .and_then(|i| args.get(i + 1))
        .map(|v| v.parse())
        .transpose()?
        .unwrap_or(0);

    let ctl = SyncControl::new();
    let keys = ctl.clone();
    // Plain thread, not tokio::io::stdin: the runtime waits for its blocking
    // stdin reader on shutdown, so the program would hang until Enter.
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            // Windows PowerShell can put a UTF-8 BOM before the first line.
            match line.trim_start_matches('\u{feff}').trim() {
                "p" => keys.pause(),
                "r" => keys.resume(),
                "s" => keys.stop(),
                _ => continue,
            }
            eprintln!("\n[{:?}]", keys.state());
        }
    });

    let delay = Duration::from_millis(delay);
    let out = match dest.strip_prefix("onedrive:") {
        Some(remote) => {
            let token = onedrive::sign_in(onedrive::Kind::Personal, |url| {
                eprintln!("Tarayıcıda Microsoft oturum açma sayfası açılıyor...");
                if onedrive::open_in_browser(url).is_err() {
                    eprintln!("Açılmadıysa bu adresi tarayıcıya yapıştırın:\n{url}");
                }
            }).await?;
            let total = std::fs::metadata(&src)?.len();
            let target = OneDriveTarget::new(token, remote, total, onedrive::session_file(remote)?, ctl.clone());
            copy(&src, Delayed(target, delay), &ctl).await?
        }
        None => copy(&src, Delayed(LocalFolderTarget::new(&dest), delay), &ctl).await?,
    };

    match out {
        Outcome::Completed => eprintln!("\ndone"),
        Outcome::Stopped { at } => eprintln!("\nstopped at {at} bytes; run again to continue"),
    }
    Ok(())
}

async fn copy(src: &str, mut target: impl ChunkTarget, ctl: &SyncControl) -> anyhow::Result<Outcome> {
    run_transfer(src.as_ref(), &mut target, &mut ctl.gate(), onedrive::CHUNK, |done, total| {
        let pct = if total == 0 { 100 } else { done * 100 / total };
        eprint!("\r{done}/{total} bytes ({pct}%)   ");
    })
    .await
}
