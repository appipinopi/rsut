use crate::config::Settings;
use crate::github;
use crate::notify::{Notification, send, log_notification};
use crate::security::{scan_repo, quarantine_risky};
use std::thread;
use std::time::Duration;

/// Periodically checks every configured repository and installs updates.
/// A repository with dangerous code is never built: it is quarantined and the
/// user is only notified.
pub fn start(settings: Settings, callback: impl Fn(String) + Send + 'static) {
    let interval = Duration::from_secs(settings.check_interval_minutes.max(1) * 60);
    thread::spawn(move || loop {
        check_all(&settings, &callback);
        thread::sleep(interval);
    });
}

/// Runs one check over every configured repository. Exposed so the GUI can
/// trigger the same logic without waiting for the timer.
pub fn check_all(settings: &Settings, callback: &dyn Fn(String)) {
    for url in &settings.github_urls {
        let name = github::repo_name(url);
        let dest = crate::util::home_dir().join(".rsut").join("repos").join(&name);
        let before = github::local_head(&dest);
        match github::clone_or_pull(url, &dest) {
            Ok(project) => {
                let after = github::local_head(&project);
                if before.is_some() && before == after {
                    callback(format!("{}: up to date", name));
                    continue;
                }
                let scan = scan_repo(&project);
                if !scan.safe {
                    // Never build a repository with dangerous code.
                    let _ = quarantine_risky(&project, &scan);
                    notify(settings, "Update blocked", &format!("{} contains unsafe code; update skipped", name), "warning");
                    callback(format!("{}: unsafe code detected, update skipped", name));
                    continue;
                }
                if !settings.auto_update {
                    callback(format!("{}: update available (auto_update is off)", name));
                    continue;
                }
                let result = github::build_project(&project);
                if result.success {
                    if let Some(binary) = result.binary {
                        let folder = crate::util::home_dir().join(".rsut").join("bin");
                        match github::copy_binary_to_folder(&binary, &folder) {
                            Ok(target) => {
                                notify(settings, "Update installed", &format!("{} was updated automatically", name), "info");
                                callback(format!("{}: updated -> {}", name, target.display()));
                            }
                            Err(error) => callback(format!("{}: built but install failed: {}", name, error)),
                        }
                    }
                } else {
                    notify(settings, "Build failed", &format!("{} build failed", name), "error");
                    callback(format!("{}: build failed", name));
                }
            }
            Err(error) => {
                notify(settings, "Update check failed", &format!("{}: {}", name, error), "error");
                callback(format!("{}: {}", name, error));
            }
        }
    }
}

fn notify(settings: &Settings, title: &str, body: &str, level: &str) {
    let note = Notification { title: title.to_string(), body: body.to_string(), level: level.to_string() };
    log_notification(&note);
    if settings.notify_enabled {
        send(&note);
    }
}
