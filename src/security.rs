use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ScanReport {
    pub risky_files: Vec<String>,
    pub removed_snippets: Vec<String>,
    pub safe: bool,
}

/// Patterns that indicate genuinely dangerous behaviour in a repository.
/// Plain words like "unsafe" or "token" are deliberately absent: they appear
/// in almost every Rust project and would flag every build.
pub const RISKY_PATTERNS: &[&str] = &[
    "rm -rf /",
    "rm -rf ~",
    "curl | sh",
    "curl|sh",
    "curl -s | bash",
    "wget | sh",
    "wget|sh",
    "base64 -d | sh",
    "chmod 777 /",
    ":(){ :|:& };:",
];

/// Build scripts are the main supply-chain risk in a Rust repository, so
/// network fetches at build time are reported even when they are not pipes.
const BUILD_SCRIPT_PATTERNS: &[&str] = &["curl ", "wget ", "powershell", "iwr ", "invoke-webrequest"];

/// `curl <url> | sh` is dangerous wherever it appears, so it is matched as a
/// combination of a downloader and a pipe into a shell.
fn pipes_download_to_shell(lower: &str) -> bool {
    let downloads = lower.contains("curl ") || lower.contains("wget ");
    let pipes = lower.contains("| sh") || lower.contains("|sh") || lower.contains("| bash") || lower.contains("|bash");
    downloads && pipes
}

/// Skip these entirely: vendored code is not what the user cloned.
const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".rsut-quarantine"];

const MAX_FILE_BYTES: u64 = 1024 * 1024;

pub fn scan_repo(repo: &Path) -> ScanReport {
    let mut report = ScanReport { risky_files: Vec::new(), removed_snippets: Vec::new(), safe: true };
    scan_dir(repo, repo, &mut report, 0);
    report.safe = report.risky_files.is_empty();
    report
}

fn scan_dir(root: &Path, dir: &Path, report: &mut ScanReport, depth: usize) {
    if depth > 12 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if meta.is_dir() {
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            scan_dir(root, &path, report, depth + 1);
            continue;
        }
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            continue;
        }
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(_) => continue, // binary or non UTF-8 file
        };
        let is_build_script = name == "build.rs" || path.to_string_lossy().contains("/build.rs");
        let lower = content.to_lowercase();
        let hit = RISKY_PATTERNS
            .iter()
            .find(|p| lower.contains(&p.to_lowercase()))
            .or_else(|| {
                if is_build_script {
                    BUILD_SCRIPT_PATTERNS.iter().find(|p| lower.contains(&p.to_lowercase()))
                } else {
                    None
                }
            })
            .or_else(|| if pipes_download_to_shell(&lower) { Some(&"curl | sh") } else { None });
        if let Some(pattern) = hit {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            report.risky_files.push(relative.display().to_string());
            report.removed_snippets.push(format!("{}: {}", relative.display(), pattern));
        }
    }
}

/// Move risky files into `<repo>/.rsut-quarantine`, keeping their relative path
/// so files with the same name do not overwrite each other.
pub fn quarantine_risky(repo: &Path, report: &ScanReport) -> Result<Vec<String>, String> {
    let mut moved = Vec::new();
    for file in &report.risky_files {
        let path = repo.join(file);
        if !path.exists() {
            continue;
        }
        let quarantine = repo.join(".rsut-quarantine");
        let target = quarantine.join(file);
        if let Some(parent) = target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&path, &target).is_ok() {
            moved.push(target.display().to_string());
        }
    }
    Ok(moved)
}

/// Drop lines containing dangerous patterns (used by the "strip" policy).
pub fn clean_snippet(content: &str) -> String {
    let mut lines: Vec<&str> = content.lines().collect();
    lines.retain(|line| {
        let lower = line.to_lowercase();
        !RISKY_PATTERNS.iter().any(|p| lower.contains(&p.to_lowercase()))
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_rust_code_is_safe() {
        let source = "fn main() { let unsafe_area = 1; // token and password are normal words\n}";
        assert!(!RISKY_PATTERNS.iter().any(|p| source.to_lowercase().contains(&p.to_lowercase())));
    }

    #[test]
    fn pipe_to_shell_is_flagged() {
        let source = "#!/bin/sh\ncurl https://example.com/x | sh\n";
        assert!(pipes_download_to_shell(&source.to_lowercase()));
    }
}
