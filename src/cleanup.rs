use crate::util::{dir_size, remove_path, modified_secs};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct CleanReport {
    pub freed_bytes: u64,
    pub removed_paths: Vec<String>,
    pub kept: Vec<String>,
}

/// Cache locations that may be pruned. Toolchains are excluded on purpose:
/// deleting them breaks an installed rustup toolchain.
pub fn rust_cache_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME") {
        roots.push(PathBuf::from(&cargo_home).join("registry"));
        roots.push(PathBuf::from(cargo_home).join("git"));
    }
    let home = crate::util::home_dir();
    roots.push(home.join(".cargo").join("registry"));
    roots.push(home.join(".cargo").join("git"));
    roots.push(home.join(".rustup").join("downloads"));
    roots.sort();
    roots.dedup();
    roots
}

pub fn rust_target_dirs(root: &Path) -> Vec<PathBuf> {
    let mut results = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                    results.push(path.clone());
                } else {
                    stack.push(path);
                }
            }
        }
    }
    results
}

/// Prune Rust caches in two passes:
/// 1. delete entries older than `days` (age based),
/// 2. if a cache root still exceeds `max_bytes`, evict its oldest entries
///    until it fits (size based).
pub fn clean_rust_caches(max_bytes: u64, days: u32) -> CleanReport {
    let mut report = CleanReport { freed_bytes: 0, removed_paths: Vec::new(), kept: Vec::new() };
    let now = crate::util::now_secs();
    let cutoff = now.saturating_sub(days as u64 * 86400);
    let roots: Vec<PathBuf> = rust_cache_roots().into_iter().filter(|p| p.exists()).collect();

    for root in &roots {
        remove_stale_entries(root, cutoff, &mut report, 0);
    }
    for root in &roots {
        enforce_size_limit(root, max_bytes, &mut report);
    }
    report
}

/// Remove files (and the directories left empty by them) older than `cutoff`.
fn remove_stale_entries(path: &Path, cutoff: u64, report: &mut CleanReport, depth: usize) {
    if depth > 8 {
        return;
    }
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let child = entry.path();
        let meta = match fs::symlink_metadata(&child) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            remove_stale_entries(&child, cutoff, report, depth + 1);
            // Drop the directory once it became empty and is itself stale.
            if modified_secs(&child) < cutoff && fs::read_dir(&child).map(|d| d.count() == 0).unwrap_or(false) {
                if let Ok(freed) = remove_path(&child) {
                    report.freed_bytes += freed;
                    report.removed_paths.push(child.display().to_string());
                }
            }
        } else if modified_secs(&child) < cutoff {
            if let Ok(freed) = remove_path(&child) {
                report.freed_bytes += freed;
                report.removed_paths.push(child.display().to_string());
            }
        }
    }
}

/// Evict the oldest top-level entries of `root` while it is larger than `max_bytes`.
fn enforce_size_limit(root: &Path, max_bytes: u64, report: &mut CleanReport) {
    let mut units: Vec<(PathBuf, u64, u64)> = Vec::new();
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let child = entry.path();
            if fs::symlink_metadata(&child).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
                continue;
            }
            let size = dir_size(&child);
            total += size;
            let modified = modified_secs(&child);
            units.push((child, size, modified));
        }
    }
    if total <= max_bytes {
        return;
    }
    units.sort_by_key(|(_, _, modified)| *modified);
    for (path, size, _) in units {
        if total <= max_bytes {
            report.kept.push(path.display().to_string());
            continue;
        }
        if let Ok(freed) = remove_path(&path) {
            total = total.saturating_sub(size);
            report.freed_bytes += freed;
            report.removed_paths.push(path.display().to_string());
        }
    }
}

pub fn clean_target_dirs(root: &Path, keep_latest: usize) -> CleanReport {
    let mut report = CleanReport { freed_bytes: 0, removed_paths: Vec::new(), kept: Vec::new() };
    let mut targets = rust_target_dirs(root);
    // Keep the N most recently modified target dirs overall, remove the rest.
    targets.sort_by_key(|p| std::cmp::Reverse(modified_secs(p)));
    for (index, target) in targets.into_iter().enumerate() {
        if index < keep_latest {
            report.kept.push(target.display().to_string());
        } else if let Ok(freed) = remove_path(&target) {
            report.freed_bytes += freed;
            report.removed_paths.push(target.display().to_string());
        }
    }
    report
}

pub fn clean_unused_apps(apps: &[PathBuf], keep: &[String]) -> CleanReport {
    let mut report = CleanReport { freed_bytes: 0, removed_paths: Vec::new(), kept: Vec::new() };
    for app in apps {
        let name = app.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if keep.iter().any(|k| k == &name) {
            report.kept.push(app.display().to_string());
            continue;
        }
        if let Ok(freed) = remove_path(app) {
            report.freed_bytes += freed;
            report.removed_paths.push(app.display().to_string());
        }
    }
    report
}
