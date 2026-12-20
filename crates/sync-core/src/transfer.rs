use crate::control::Gate;
use anyhow::Result;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Where chunks go: a local folder (iCloud Drive) or, later, a OneDrive
/// upload session. The target owns the resume point, so a stopped transfer
/// picks up from it even after the app restarts.
#[allow(async_fn_in_trait)] // only implemented in this workspace
pub trait ChunkTarget {
    /// Bytes the target already holds; the transfer continues from here.
    async fn committed(&mut self) -> Result<u64>;
    /// Discard everything; used when the source no longer matches.
    async fn reset(&mut self) -> Result<()>;
    /// Write `data` at `offset`. May be dropped mid-way on pause/stop;
    /// the next `committed()` must still be truthful.
    async fn put_chunk(&mut self, offset: u64, data: &[u8]) -> Result<()>;
    async fn finish(&mut self) -> Result<()>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    /// Stopped by the user; `at` bytes are safe at the target.
    Stopped { at: u64 },
}

pub async fn run_transfer<T: ChunkTarget>(
    src: &Path,
    target: &mut T,
    gate: &mut Gate,
    chunk_size: usize,
    mut progress: impl FnMut(u64, u64),
) -> Result<Outcome> {
    let mut file = tokio::fs::File::open(src).await?;
    let total = file.metadata().await?.len();

    let mut offset = target.committed().await?;
    if offset > total {
        // shortcut: size-only check; a same-size edit needs a hash/mtime check.
        target.reset().await?;
        offset = 0;
    }
    progress(offset, total);

    let mut buf = vec![0u8; chunk_size];
    while offset < total {
        if gate.checkpoint().await.is_err() {
            return Ok(Outcome::Stopped { at: offset });
        }

        file.seek(std::io::SeekFrom::Start(offset)).await?;
        let want = chunk_size.min((total - offset) as usize);
        file.read_exact(&mut buf[..want]).await?;

        tokio::select! {
            r = target.put_chunk(offset, &buf[..want]) => {
                r?;
                offset += want as u64;
                progress(offset, total);
            }
            // Pause/stop mid-chunk: drop the write now. Loop back to the
            // checkpoint, which waits (pause) or returns (stop).
            _ = gate.interrupted() => {
                offset = target.committed().await?;
            }
        }
    }

    target.finish().await?;
    Ok(Outcome::Completed)
}
