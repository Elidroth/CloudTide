//! "İsteğe bağlı": files show in Explorer but download only when opened,
//! through the Windows Cloud Files API (the one OneDrive's own client uses).
//! The account folder is registered as a sync root; the engine puts
//! placeholders in it, and Windows asks `fetch_data` for their bytes.

use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, bail};
use cloud_filter::error::{CResult, CloudErrorKind};
use cloud_filter::filter::{Request, SyncFilter, info, ticket};
use cloud_filter::metadata::Metadata;
use cloud_filter::placeholder::{ConvertOptions, Placeholder};
use cloud_filter::placeholder_create_info::PlaceholderCreateInfo;
use cloud_filter::root::{Connection, HydrationType, PopulationType, ProtectionMode, SecurityId, Session, SyncRootId, SyncRootIdBuilder, SyncRootInfo};
use cloud_filter::utility::{FileTime, WriteAt};
use reqwest::StatusCode;

use crate::limit::{Meter, RateLimit};
use crate::sync::Cloud;

/// Bytes handed to Windows at a time; a multiple of the 4 KiB it requires.
const PIECE: usize = 1024 * 1024;

/// Keeps the account folder connected; Explorer can open placeholders only
/// while this lives (the app runs in the tray for that).
pub struct Provider {
    _conn: Connection<Filter>,
}

/// Registers `root` as a cloud folder (once) and connects to it.
pub fn attach(root: &Path, account: &str, drive: Cloud, down: RateLimit, meter: Meter) -> Result<Provider> {
    std::fs::create_dir_all(root)?;
    let id = root_id(account)?;
    // The account's folder moved: register the new one instead.
    if id.is_registered()? && id.info()?.path() != root {
        id.unregister()?;
    }
    if !id.is_registered()? {
        let info = SyncRootInfo::default()
            .with_display_name(format!("CloudTide - {account}"))
            .with_icon("%SystemRoot%\\system32\\imageres.dll,-1043")
            .with_version("1")
            .with_hydration_type(HydrationType::Progressive)
            .with_population_type(PopulationType::AlwaysFull)
            .with_protection_mode(ProtectionMode::Personal)
            .with_allow_pinning(true)
            .with_path(root)?;
        id.register(info).context("klasör Windows'a bulut klasörü olarak kaydedilemedi")?;
    }
    let rt = tokio::runtime::Handle::current();
    let conn = Session::new().connect(root, Filter { drive, down, meter, rt }).context("bulut klasörüne bağlanılamadı")?;
    Ok(Provider { _conn: conn })
}

fn root_id(account: &str) -> Result<SyncRootId> {
    Ok(SyncRootIdBuilder::new("CloudTide").user_security_id(SecurityId::current_user()?).account_name(account).build())
}

/// Removes the cloud folder registration. Placeholders not downloaded are
/// deleted by Windows (they are on OneDrive); downloaded files stay.
pub fn unregister(account: &str) -> Result<()> {
    // Not asked "is it registered?" first: Windows can answer "no" for a
    // registered root whose folder it cannot reach.
    root_id(account)?.unregister().context("bulut klasörü kaydı kaldırılamadı")
}

fn file_time(unix: i64) -> FileTime {
    FileTime::from_unix_time_secs(unix).unwrap_or_default()
}

/// An empty file standing for the OneDrive item `id`; it downloads when opened.
pub fn create_placeholder(dest: &Path, id: &str, size: u64, mtime: i64) -> Result<()> {
    let (Some(dir), Some(name)) = (dest.parent(), dest.file_name()) else { bail!("geçersiz yol") };
    std::fs::create_dir_all(dir)?;
    let t = file_time(mtime);
    let md = Metadata::file().size(size).written(t).changed(t).created(t).accessed(t);
    PlaceholderCreateInfo::new(name).metadata(md).blob(id.as_bytes().to_vec()).mark_in_sync().create(dir)?;
    Ok(())
}

/// Turns a downloaded file into a placeholder and frees its space; one that
/// already is a placeholder is left alone (the user may have opened it).
/// `true` if it was converted.
pub fn release(path: &Path, id: &str) -> Result<bool> {
    let mut ph = Placeholder::options().exclusive().write_access().open(path)?;
    if ph.info()?.is_some() {
        return Ok(false);
    }
    ph.convert_to_placeholder(ConvertOptions::default().mark_in_sync().dehydrate().blob(id.as_bytes().to_vec()), None)?;
    Ok(true)
}

/// A placeholder whose contents are not (all) on this device.
pub fn is_offline(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    md.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

struct Filter {
    drive: Cloud,
    down: RateLimit,
    meter: Meter,
    rt: tokio::runtime::Handle,
}

impl Filter {
    /// Downloads `want` (widened to Windows' 4 KiB alignment) into the placeholder.
    // shortcut: opening a file ignores "Duraklat", since the user asked for it
    // right then; the speed limit still applies.
    async fn fill(&self, ticket: &ticket::FetchData, id: &str, want: Range<u64>, size: u64) -> Result<()> {
        let start = want.start - want.start % 4096;
        let end = want.end.div_ceil(4096).saturating_mul(4096).min(size);
        if start >= end {
            return Ok(());
        }
        let mut resp = self.drive.content_range(id, start..end).await?;
        let mut skip = match resp.status() {
            StatusCode::PARTIAL_CONTENT => 0,
            StatusCode::OK => start, // the server sent the whole file
            s => bail!("indirilemedi ({s})"),
        };
        let mut at = start;
        let mut buf = Vec::with_capacity(PIECE);
        while at < end {
            let Some(mut b) = resp.chunk().await? else { break };
            let cut = (skip as usize).min(b.len());
            skip -= cut as u64;
            let mut b = b.split_off(cut);
            b.truncate((end - at - buf.len() as u64) as usize);
            self.down.take(b.len()).await;
            self.meter.add(b.len());
            buf.extend_from_slice(&b);
            if buf.len() >= PIECE || at + buf.len() as u64 >= end {
                ticket.write_at(&buf, at)?;
                at += buf.len() as u64;
                buf.clear();
                let _ = ticket.report_progress(size, at);
            }
        }
        if at < end {
            bail!("bağlantı kesildi ({at} / {end} bayt)");
        }
        Ok(())
    }
}

impl SyncFilter for Filter {
    fn fetch_data(&self, req: Request, ticket: ticket::FetchData, info: info::FetchData) -> CResult<()> {
        let id = String::from_utf8_lossy(req.file_blob()).into_owned();
        self.rt.block_on(self.fill(&ticket, &id, info.required_file_range(), req.file_size())).map_err(|e| {
            eprintln!("İsteğe bağlı: {} açılamadı: {e:#}", req.path().display());
            CloudErrorKind::NetworkUnavailable
        })
    }

    // Explorer's delete, rename and "Alan boşalt" go ahead; the next sync
    // pass carries deletes and renames over to OneDrive.
    fn delete(&self, _: Request, ticket: ticket::Delete, _: info::Delete) -> CResult<()> {
        ticket.pass().map_err(|_| CloudErrorKind::InvalidRequest)
    }

    fn rename(&self, _: Request, ticket: ticket::Rename, _: info::Rename) -> CResult<()> {
        ticket.pass().map_err(|_| CloudErrorKind::InvalidRequest)
    }

    fn dehydrate(&self, _: Request, ticket: ticket::Dehydrate, _: info::Dehydrate) -> CResult<()> {
        ticket.pass().map_err(|_| CloudErrorKind::InvalidRequest)
    }
}
