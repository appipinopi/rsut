use crate::util::trim_output;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct BuildResult {
    pub url: String,
    pub success: bool,
    pub output: String,
    pub binary: Option<PathBuf>,
    pub release_url: Option<String>,
}

pub fn parse_github_url(url: &str) -> Option<(String, String)> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_prefix("https://github.com/").or_else(|| url.strip_prefix("http://github.com/"))?;
    let parts: Vec<&str> = url.split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    let owner = parts[0];
    let repo = parts[1].trim_end_matches(".git");
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

pub fn clone_or_pull(url: &str, dest: &Path) -> Result<PathBuf, String> {
    if !crate::util::which("git") {
        return Err("git not found".to_string());
    }
    if dest.join(".git").exists() {
        let output = crate::util::run("git", &["pull", "--ff-only"], Some(dest)).map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(trim_output(&output));
        }
    } else {
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let output = crate::util::run("git", &["clone", url, dest.to_str().unwrap_or("")], None).map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(trim_output(&output));
        }
    }
    Ok(dest.to_path_buf())
}

pub fn build_project(project: &Path) -> BuildResult {
    let url = project.display().to_string();
    if !project.join("Cargo.toml").exists() {
        return BuildResult { url, success: false, output: "Cargo.toml not found".to_string(), binary: None, release_url: None };
    }
    let output = match crate::util::run("cargo", &["build", "--release"], Some(project)) {
        Ok(output) => output,
        Err(error) => {
            return BuildResult { url, success: false, output: error.to_string(), binary: None, release_url: None };
        }
    };
    let success = output.status.success();
    let text = trim_output(&output);
    let binary = if success {
        find_binary(project)
    } else {
        None
    };
    BuildResult { url, success, output: text, binary, release_url: None }
}

pub fn find_binary(project: &Path) -> Option<PathBuf> {
    let target = project.join("target").join("release");
    let name = project.file_name()?.to_str()?;
    let candidate = target.join(format!("{}{}", name, crate::util::exe_suffix()));
    if candidate.exists() {
        return Some(candidate);
    }
    if let Ok(entries) = fs::read_dir(&target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext.is_empty() || ext == "exe" {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub fn copy_binary_to_folder(binary: &Path, folder: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = folder.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::create_dir_all(folder);
    let target = folder.join(binary.file_name().unwrap_or_default());
    fs::copy(binary, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn github_release(url: &str, tag: &str, binary: &Path) -> Result<String, String> {
    if !crate::util::which("gh") {
        return Err("gh CLI not found".to_string());
    }
    let (owner, repo) = parse_github_url(url).ok_or_else(|| "invalid github url".to_string())?;
    let full = format!("{}/{}", owner, repo);
    let output = crate::util::run(
        "gh",
        &["release", "create", tag, binary.to_str().unwrap_or(""), "--repo", &full, "--title", tag, "--notes", "Automated release by rsut"],
        None,
    ).map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(trim_output(&output))
    } else {
        Err(trim_output(&output))
    }
}

/// Repository name used for the local clone directory.
pub fn repo_name(url: &str) -> String {
    parse_github_url(url)
        .map(|(_, repo)| repo)
        .unwrap_or_else(|| "repo".to_string())
}

/// Commit currently checked out in a local clone (`git rev-parse HEAD`).
pub fn local_head(repo: &Path) -> Option<String> {
    let output = crate::util::run("git", &["rev-parse", "HEAD"], Some(repo)).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Latest commit on the default branch, resolved without cloning.
pub fn remote_head(url: &str) -> Option<String> {
    if !crate::util::which("git") {
        return None;
    }
    let output = crate::util::run("git", &["ls-remote", url, "HEAD"], None).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().next().map(|sha| sha.to_string())
}

/// True when the remote has a commit the local clone does not have.
pub fn check_update(url: &str, local_head: &str) -> bool {
    match remote_head(url) {
        Some(remote) if !local_head.is_empty() => remote != local_head,
        _ => false,
    }
}
