//! First-run model downloader.
//!
//! The distributable ships no model bytes. This module downloads the
//! pinned files from `download_catalog()` (core) over HTTPS into the
//! models directory, verifies size + SHA-256, and only then atomically
//! renames the `.part` file into place. A corrupt or truncated
//! download can therefore never masquerade as a valid model, and a
//! previously valid file is never clobbered by a failed re-download.
//!
//! Rules enforced here (penetration-test mindset):
//! - HTTPS only; plain-http URLs are refused.
//! - Catalog destinations must stay inside the models directory
//!   (no `..`, no absolute paths) — checked again at download time.
//! - Redirects stay on the default ureq limit (5); TLS is rustls.
//! - Write to `<file>.part` in the target directory, fsync, verify,
//!   then rename. `.part` leftovers are removed on failure.

use speaking_partner_core::models::{
    download_catalog, sha256_of_file, validate_entry, DownloadEntry,
};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Number of bytes between progress callbacks.
const PROGRESS_EVERY: u64 = 8 * 1024 * 1024;

/// Result of attempting one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadOutcome {
    AlreadyPresent,
    Downloaded,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(180))
        .timeout_write(Duration::from_secs(60))
        .user_agent("speaking-partner/0.1 (offline AI speaking partner)")
        .build()
}

/// Resolve an entry's destination under `root`, rejecting escapes.
fn dest_for(root: &std::path::Path, entry: &speaking_partner_core::models::ModelEntry) -> Result<PathBuf, String> {
    let rel = std::path::Path::new(&entry.file);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_)))
    {
        return Err(format!("unsafe model destination: {}", entry.file));
    }
    Ok(root.join(rel))
}

/// True when the file already exists with the pinned size and hash.
pub fn is_present(root: &std::path::Path, entry: &speaking_partner_core::models::ModelEntry) -> bool {
    // Dev checkouts keep GGUFs in nested dirs; shipped layout is flat.
    for cand in [
        root.join(&entry.file),
        root.join("audio-cpp/models").join(&entry.file),
        root.join("models").join(&entry.file),
    ] {
        if cand.is_file() {
            let dir = cand.parent().unwrap_or(root).to_path_buf();
            let mut probe = entry.clone();
            // validate_entry joins dir+file; strip subdirs for probes
            // in nested layouts by validating against the file's dir
            // with the bare file name when the entry has none.
            if let Some(name) = cand.file_name().map(|n| n.to_string_lossy().into_owned()) {
                probe.file = name;
            }
            if validate_entry(&dir, &probe).is_ok() {
                return true;
            }
        }
    }
    false
}

/// Download one catalog entry into `root` (flat layout).
/// `progress(done_bytes, total_bytes)` is called periodically.
pub fn download_entry(
    root: &std::path::Path,
    item: &DownloadEntry,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<DownloadOutcome, String> {
    let entry = &item.entry;
    if !entry.download_url.starts_with("https://") {
        return Err(format!(
            "refusing non-HTTPS download URL for {}: {}",
            entry.file, entry.download_url
        ));
    }
    let dest = dest_for(root, entry)?;
    if dest.is_file() {
        if let Ok(()) = validate_entry(
            dest.parent().unwrap_or(root),
            &{
                let mut e = entry.clone();
                e.file = dest
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                e
            },
        ) {
            return Ok(DownloadOutcome::AlreadyPresent);
        }
    }
    let parent = dest.parent().unwrap_or(root);
    fs::create_dir_all(parent)
        .map_err(|e| format!("create {}: {e}", parent.display()))?;
    let part = parent.join(format!(
        ".{}.part",
        dest.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model".to_string())
    ));

    let resp = agent()
        .get(&entry.download_url)
        .call()
        .map_err(|e| format!("GET {}: {e}", entry.download_url))?;
    let total = entry.bytes;
    let mut reader = resp.into_reader();
    let mut out = fs::File::create(&part)
        .map_err(|e| format!("create {}: {e}", part.display()))?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    let mut next_report = 0u64;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                out.write_all(&buf[..n])
                    .map_err(|e| format!("write {}: {e}", part.display()))?;
                done += n as u64;
                if done >= next_report {
                    progress(done, total);
                    next_report = done + PROGRESS_EVERY;
                }
                // Hard guard: never write past expected size + slack.
                if entry.bytes > 0 && done > entry.bytes.saturating_add(1024 * 1024) {
                    let _ = fs::remove_file(&part);
                    return Err(format!(
                        "download of {} exceeded expected size ({} > {})",
                        entry.file, done, entry.bytes
                    ));
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&part);
                return Err(format!("read {}: {e}", entry.file));
            }
        }
    }
    out.sync_all()
        .map_err(|e| format!("sync {}: {e}", part.display()))?;
    drop(out);
    progress(done, total);

    // Verify size, then hash, before the file becomes visible.
    let actual_len =
        fs::metadata(&part).map_err(|e| format!("stat {}: {e}", part.display()))?.len();
    if entry.bytes > 0 && actual_len != entry.bytes {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "size mismatch for {}: expected {} bytes, got {}",
            entry.file, entry.bytes, actual_len
        ));
    }
    if entry.sha256.len() == 64 {
        let actual = sha256_of_file(&part)
            .map_err(|e| format!("hash {}: {e}", part.display()))?;
        if actual != entry.sha256 {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "sha256 mismatch for {}: expected {}, got {} (download discarded)",
                entry.file, entry.sha256, actual
            ));
        }
    }
    if dest.exists() {
        fs::remove_file(&dest).map_err(|e| format!("replace {}: {e}", dest.display()))?;
    }
    fs::rename(&part, &dest)
        .map_err(|e| format!("install {} -> {}: {e}", part.display(), dest.display()))?;
    Ok(DownloadOutcome::Downloaded)
}

/// Entries for one install set (empty for unknown sets).
pub fn entries_for_set(set: &str) -> Vec<DownloadEntry> {
    download_catalog()
        .into_iter()
        .filter(|c| c.set == set)
        .collect()
}

/// Download a whole set, reporting per-file progress lines.
pub fn download_set(
    root: &std::path::Path,
    set: &str,
    report: &mut dyn FnMut(String),
) -> Result<(), String> {
    let items = entries_for_set(set);
    if items.is_empty() {
        return Err(format!("unknown model set '{set}'"));
    }
    let total_bytes: u64 = items.iter().map(|c| c.entry.bytes).sum();
    report(format!(
        "Downloading set '{set}': {} file(s), {:.1} MiB total -> {}",
        items.len(),
        total_bytes as f64 / 1_048_576.0,
        root.display()
    ));
    for item in &items {
        let e = &item.entry;
        report(format!(
            "{} ({:.1} MiB) [{}]",
            e.file,
            e.bytes as f64 / 1_048_576.0,
            e.license
        ));
        let mut last_pct = 0u32;
        let outcome = download_entry(root, item, &mut |done, total| {
            let pct = if total > 0 {
                ((done as u128 * 100) / total as u128) as u32
            } else {
                0
            };
            if pct >= last_pct + 5 || pct == 100 {
                last_pct = pct;
                report(format!("  {}: {pct}%", e.file));
            }
        })?;
        match outcome {
            DownloadOutcome::AlreadyPresent => report(format!("  {} already present", e.file)),
            DownloadOutcome::Downloaded => report(format!("  {} done", e.file)),
        }
    }
    report(format!("Set '{set}' ready."));
    Ok(())
}
