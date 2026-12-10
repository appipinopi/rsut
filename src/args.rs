use rsut::appmgr;
use rsut::cleanup;
use rsut::config;
use rsut::github;
use rsut::notify::{Notification, send, log_notification};
use rsut::scheduler;
use rsut::security;
use rsut::util;
use std::env;
use std::path::PathBuf;

pub fn run() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_help();
        return;
    }
    match args[1].as_str() {
        "help" | "--help" | "-h" => print_help(),
        "gui" => cmd_gui(),
        "clean" => cmd_clean(&args[2..]),
        "cache" => cmd_cache(&args[2..]),
        "build" => cmd_build(&args[2..]),
        "update" => cmd_update(&args[2..]),
        "apps" => cmd_apps(&args[2..]),
        "monitor" => cmd_monitor(&args[2..]),
        "config" => cmd_config(&args[2..]),
        "scan" => cmd_scan(&args[2..]),
        "notify-test" => cmd_notify_test(),
        _ => {
            eprintln!("unknown command: {}", args[1]);
            print_help();
        }
    }
}

fn print_help() {
    println!("rsut - Rust storage cleanup, GitHub builder and app manager");
    println!();
    println!("Usage: rsut [command]   (run without arguments to open the window)");
    println!();
    println!("Commands:");
    println!("  gui                           Open the desktop window");
    println!("  clean <path> [--keep N]        Clean Rust target dirs in a project tree");
    println!("  cache [--max 10G] [--days 14]  Clean Rust caches exceeding limits");
    println!("  build <github-url> [--out DIR]  Clone, build, release, install");
    println!("  update [--url URL]             Check and apply updates");
    println!("  apps <dir> [--keep a,b]        List/delete unused apps");
    println!("  monitor [--interval M]          Start periodic update monitor");
    println!("  config [key value]             Show or set configuration");
    println!("  scan <path>                   Scan repo for risky code");
    println!("  notify-test                   Send a test notification");
}

fn cmd_gui() {
    #[cfg(feature = "gui")]
    crate::gui::run();
    #[cfg(not(feature = "gui"))]
    eprintln!("this build was compiled without the gui feature");
}

fn cmd_clean(args: &[String]) {
    let path = positional(args).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let keep = parse_keep(args).unwrap_or(1);
    let report = cleanup::clean_target_dirs(&path, keep);
    println!("freed: {}", util::human_size(report.freed_bytes));
    for removed in &report.removed_paths {
        println!("removed: {}", removed);
    }
    for kept in &report.kept {
        println!("kept: {}", kept);
    }
}

fn cmd_cache(args: &[String]) {
    let mut settings = config::load();
    for index in 0..args.len() {
        if args[index] == "--max" && index + 1 < args.len() {
            if let Some(size) = util::parse_size(&args[index + 1]) {
                settings.max_cache_bytes = size;
            }
        }
        if args[index] == "--days" && index + 1 < args.len() {
            if let Ok(days) = args[index + 1].parse() {
                settings.cache_days = days;
            }
        }
    }
    let report = cleanup::clean_rust_caches(settings.max_cache_bytes, settings.cache_days);
    println!("freed: {}", util::human_size(report.freed_bytes));
    for removed in &report.removed_paths {
        println!("removed: {}", removed);
    }
    config::save(&settings);
}

fn parse_keep(args: &[String]) -> Option<usize> {
    parse_flag(args, "--keep").and_then(|value| value.parse().ok())
}

/// Value of `--name value` in an argument list.
fn parse_flag<'a>(args: &'a [String], name: &str) -> Option<&'a String> {
    args.iter().position(|a| a == name).and_then(|index| args.get(index + 1))
}

/// First argument that is not an option (does not start with '-').
fn positional(args: &[String]) -> Option<&String> {
    args.iter().find(|arg| !arg.starts_with('-'))
}

fn cmd_build(args: &[String]) {
    let url = match positional(args) {
        Some(url) => url.clone(),
        None => {
            eprintln!("usage: rsut build <github-url> [--out DIR]");
            return;
        }
    };
    if github::parse_github_url(&url).is_none() {
        eprintln!("invalid github url");
        return;
    }
    let out = parse_flag(args, "--out").map(PathBuf::from);
    let name = github::repo_name(&url);
    let dest = util::home_dir().join(".rsut").join("repos").join(&name);
    match github::clone_or_pull(&url, &dest) {
        Ok(project) => {
            let scan = security::scan_repo(&project);
            if !scan.safe {
                println!("unsafe code found:");
                for item in &scan.removed_snippets {
                    println!("  {}", item);
                }
                match config::load().unsafe_code_policy.as_str() {
                    "quarantine" => {
                        let _ = security::quarantine_risky(&project, &scan);
                        println!("risky files quarantined; continuing build");
                    }
                    "ignore" => println!("unsafe code ignored (policy = ignore)"),
                    _ => {
                        eprintln!("build aborted due to unsafe code (policy = abort)");
                        return;
                    }
                }
            }
            println!("building...");
            let result = github::build_project(&project);
            println!("{}", result.output);
            if result.success {
                if let Some(binary) = result.binary {
                    let folder = out.unwrap_or_else(|| util::home_dir().join(".rsut").join("bin"));
                    match github::copy_binary_to_folder(&binary, &folder) {
                        Ok(target) => println!("installed: {}", target.display()),
                        Err(error) => eprintln!("install failed: {}", error),
                    }
                    let tag = format!("v{}", util::now_secs());
                    match github::github_release(&url, &tag, &binary) {
                        Ok(info) => println!("release: {}", info),
                        Err(error) => eprintln!("release skipped: {}", error),
                    }
                    let note = Notification {
                        title: "Build succeeded".to_string(),
                        body: format!("{} built and installed", name),
                        level: "info".to_string(),
                    };
                    send(&note);
                    log_notification(&note);
                }
            } else {
                let note = Notification {
                    title: "Build failed".to_string(),
                    body: format!("{} build failed", name),
                    level: "error".to_string(),
                };
                send(&note);
                log_notification(&note);
            }
        }
        Err(error) => eprintln!("clone failed: {}", error),
    }
}

fn cmd_update(args: &[String]) {
    let mut settings = config::load();
    let requested = positional(args)
        .cloned()
        .or_else(|| parse_flag(args, "--url").cloned());
    if let Some(url) = requested {
        if !settings.github_urls.contains(&url) {
            settings.github_urls.push(url);
        }
    }
    config::save(&settings);

    if settings.github_urls.is_empty() {
        println!("no repositories configured; add one with: rsut update <github-url>");
        return;
    }
    for url in settings.github_urls.clone() {
        let name = github::repo_name(&url);
        let dest = util::home_dir().join(".rsut").join("repos").join(&name);
        let previous = github::local_head(&dest);
        if let Ok(project) = github::clone_or_pull(&url, &dest) {
            let current = github::local_head(&project);
            if previous.is_some() && previous == current {
                println!("{}: up to date", name);
                continue;
            }
            let scan = security::scan_repo(&project);
            if !scan.safe {
                // Never build a repository with dangerous code: report only.
                let _ = security::quarantine_risky(&project, &scan);
                println!("{}: unsafe code detected, update skipped", name);
                for item in &scan.removed_snippets {
                    println!("  {}", item);
                }
                if settings.notify_enabled {
                    let note = Notification {
                        title: "Update blocked".to_string(),
                        body: format!("{} contains unsafe code; update skipped", name),
                        level: "warning".to_string(),
                    };
                    send(&note);
                    log_notification(&note);
                }
                continue;
            }
            if !settings.auto_update {
                println!("{}: update available (auto_update is off)", name);
                continue;
            }
            let result = github::build_project(&project);
            if result.success {
                if let Some(binary) = result.binary {
                    let folder = util::home_dir().join(".rsut").join("bin");
                    match github::copy_binary_to_folder(&binary, &folder) {
                        Ok(target) => println!("{}: updated -> {}", name, target.display()),
                        Err(error) => println!("{}: built but install failed: {}", name, error),
                    }
                    if settings.notify_enabled {
                        let note = Notification {
                            title: "Update installed".to_string(),
                            body: format!("{} was updated automatically", name),
                            level: "info".to_string(),
                        };
                        send(&note);
                        log_notification(&note);
                    }
                }
            } else {
                println!("{}: build failed", name);
            }
        } else {
            eprintln!("{}: clone or pull failed", name);
        }
    }
}

fn cmd_apps(args: &[String]) {
    let dir = positional(args).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let keep: Vec<String> = parse_flag(args, "--keep")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let apps = appmgr::list_apps(&[dir.clone()]);
    println!("found {} apps", apps.len());
    for app in &apps {
        println!("{} {} {}", app.name, util::human_size(app.size), app.last_used);
    }
    if !keep.is_empty() {
        let report = appmgr::delete_apps(&apps, &keep);
        println!("freed: {}", util::human_size(report.freed_bytes));
        for removed in &report.removed_paths {
            println!("removed: {}", removed);
        }
    }
}

fn cmd_monitor(args: &[String]) {
    let mut settings = config::load();
    for index in 0..args.len() {
        if args[index] == "--interval" && index + 1 < args.len() {
            if let Ok(mins) = args[index + 1].parse() {
                settings.check_interval_minutes = mins;
            }
        }
        if args[index] == "--url" && index + 1 < args.len() {
            let url = args[index + 1].clone();
            if !settings.github_urls.contains(&url) {
                settings.github_urls.push(url);
            }
        }
    }
    config::save(&settings);
    println!("monitoring every {} minutes", settings.check_interval_minutes);
    scheduler::start(settings, |message| println!("{}", message));
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn cmd_config(args: &[String]) {
    let mut settings = config::load();
    if args.len() >= 2 {
        match args[0].as_str() {
            "max_cache_bytes" => {
                if let Some(size) = util::parse_size(&args[1]) { settings.max_cache_bytes = size; }
            }
            "cache_days" => { if let Ok(v) = args[1].parse() { settings.cache_days = v; } }
            "app_retain" => { if let Ok(v) = args[1].parse() { settings.app_retain = v; } }
            "check_interval_minutes" => { if let Ok(v) = args[1].parse() { settings.check_interval_minutes = v; } }
            "auto_update" => { settings.auto_update = args[1] == "true"; }
            "unsafe_code_policy" => { settings.unsafe_code_policy = args[1].clone(); }
            "notify_enabled" => { settings.notify_enabled = args[1] == "true"; }
            _ => eprintln!("unknown key: {}", args[0]),
        }
        config::save(&settings);
        println!("saved");
    } else {
        println!("max_cache_bytes: {}", util::human_size(settings.max_cache_bytes));
        println!("cache_days: {}", settings.cache_days);
        println!("app_retain: {}", settings.app_retain);
        println!("github_urls: {}", settings.github_urls.join(", "));
        println!("check_interval_minutes: {}", settings.check_interval_minutes);
        println!("auto_update: {}", settings.auto_update);
        println!("unsafe_code_policy: {}", settings.unsafe_code_policy);
        println!("notify_enabled: {}", settings.notify_enabled);
    }
}

fn cmd_scan(args: &[String]) {
    let path = positional(args).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let report = security::scan_repo(&path);
    println!("safe: {}", report.safe);
    for file in &report.risky_files {
        println!("risky: {}", file);
    }
    for snippet in &report.removed_snippets {
        println!("snippet: {}", snippet);
    }
}

fn cmd_notify_test() {
    let note = Notification {
        title: "rsut".to_string(),
        body: "Notification system is working".to_string(),
        level: "info".to_string(),
    };
    send(&note);
    log_notification(&note);
    println!("notification sent");
}
