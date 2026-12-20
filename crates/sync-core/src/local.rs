//! Target for a synced folder on disk, e.g. iCloud Drive
//! (`%USERPROFILE%\iCloudDrive`): iCloud for Windows uploads what lands there.
//! Data goes to `<name>.dcpart`; its length is the resume point and it is
//! renamed into place only when complete, so the cloud never sees half a file.

use crate::transfer::ChunkTarget;
use anyhow::Result;
use std::path::PathBuf;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

pub struct LocalFolderTarget {
    dest: PathBuf,
    part: PathBuf,
}

impl LocalFolderTarget {
    pub fn new(dest: impl Into<PathBuf>) -> Self {
        let dest = dest.into();
        let mut part = dest.clone().into_os_string();
        part.push(".dcpart");
        Self { dest, part: part.into() }
    }
}

impl ChunkTarget for LocalFolderTarget {
    async fn committed(&mut self) -> Result<u64> {
        match tokio::fs::metadata(&self.part).await {
            Ok(m) => Ok(m.len()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(e.into()),
        }
    }

    async fn reset(&mut self) -> Result<()> {
        match tokio::fs::remove_file(&self.part).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    async fn put_chunk(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        if let Some(dir) = self.part.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&self.part)
            .await?;
        f.set_len(offset).await?; // drop any torn tail from an aborted chunk
        f.seek(std::io::SeekFrom::Start(offset)).await?;
        f.write_all(data).await?;
        f.flush().await?;
        Ok(())
    }

    async fn finish(&mut self) -> Result<()> {
        if tokio::fs::metadata(&self.part).await.is_err() {
            // empty source: nothing was ever written
            tokio::fs::write(&self.part, b"").await?;
        }
        tokio::fs::rename(&self.part, &self.dest).await?;
        Ok(())
    }
}
