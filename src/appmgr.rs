use crate::util::{dir_size, remove_path, modified_secs};
use crate::cleanup::CleanReport;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub last_used: u64,
}

pub fn list_apps(dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut apps = Vec::new();
    for dir in dirs {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if !meta.is_dir() && !meta.is_file() {
                continue;
            }
            let size = if meta.is_dir() { dir_size(&path) } else { meta.len() };
            apps.push(AppEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                path,
                size,
                last_used: modified_secs(&entry.path()),
            });
        }
    }
    apps
}

pub fn delete_apps(apps: &[AppEntry], keep: &[String]) -> CleanReport {
    let mut report = crate::cleanup::CleanReport { freed_bytes: 0, removed_paths: Vec::new(), kept: Vec::new() };
    for app in apps {
        if keep.iter().any(|k| k == &app.name) {
            report.kept.push(app.path.display().to_string());
            continue;
        }
        if let Ok(freed) = remove_path(&app.path) {
            report.freed_bytes += freed;
            report.removed_paths.push(app.path.display().to_string());
        }
    }
    report
}

pub fn prune_old_builds(project: &Path, keep: usize) -> CleanReport {
    let mut report = crate::cleanup::CleanReport { freed_bytes: 0, removed_paths: Vec::new(), kept: Vec::new() };
    let target = project.join("target");
    if !target.exists() {
        return report;
    }
    let mut builds: Vec<(PathBuf, u64)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let modified = modified_secs(&path);
                builds.push((path, modified));
            }
        }
    }
    builds.sort_by_key(|b| std::cmp::Reverse(b.1));
    for (index, (path, _)) in builds.into_iter().enumerate() {
        if index < keep {
            report.kept.push(path.display().to_string());
        } else {
            if let Ok(freed) = remove_path(&path) {
                report.freed_bytes += freed;
                report.removed_paths.push(path.display().to_string());
            }
        }
    }
    report
}
