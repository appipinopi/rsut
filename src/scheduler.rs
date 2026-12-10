use crate::config::Settings;
use crate::github;
use crate::notify::{Notification, send, log_notification};
use crate::security::{scan_repo, quarantine_risky};
use std::thread;
use std::time::Duration;

pub fn start(settings: Settings, callback: impl Fn(String) + Send + 'static) {
    let interval = Duration::from_secs(settings.check_interval_minutes.max(1) * 60);
    thread::spawn(move || loop {
        thread::sleep(interval);
        for url in &settings.github_urls {
            let name = url.split('/').last().unwrap_or("repo").to_string();
            let dest = crate::util::home_dir().join(".rsut").join("repos").join(&name);
            match github::clone_or_pull(url, &dest) {
                Ok(project) => {
                    let scan = scan_repo(&project);
                    if !scan.safe {
                        let _ = quarantine_risky(&project, &scan);
                        let note = Notification {
                            title: "Unsafe code detected".to_string(),
                            body: format!("{} risky files quarantined in {}", scan.risky_files.len(), name),
                            level: "warning".to_string(),
                        };
                        send(&note);
                        log_notification(&note);
                        continue;
                    }
                    if settings.auto_update {
                        let result = github::build_project(&project);
                        if result.success {
                            if let Some(binary) = result.binary {
                                let folder = crate::util::home_dir().join(".rsut").join("bin");
                                let _ = github::copy_binary_to_folder(&binary, &folder);
                                let tag = format!("v{}", crate::util::now_secs());
                                let _ = github::github_release(url, &tag, &binary);
                            }
                            let note = Notification {
                                title: "Update built".to_string(),
                                body: format!("{} updated and installed", name),
                                level: "info".to_string(),
                            };
                            send(&note);
                            log_notification(&note);
                        } else {
                            let note = Notification {
                                title: "Build failed".to_string(),
                                body: format!("{} build failed: {}", name, result.output.chars().take(200).collect::<String>()),
                                level: "error".to_string(),
                            };
                            send(&note);
                            log_notification(&note);
                        }
                    }
                    callback(format!("checked {}", url));
                }
                Err(error) => {
                    let note = Notification {
                        title: "Update check failed".to_string(),
                        body: format!("{}: {}", name, error),
                        level: "error".to_string(),
                    };
                    send(&note);
                    log_notification(&note);
                }
            }
        }
    });
}
