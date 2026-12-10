use eframe::egui;
use rsut::{appmgr, cleanup, config, github, notify, scheduler, security, util};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "rsut",
        options,
        Box::new(|_cc| Ok(Box::new(RsutApp::new()))),
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Clean,
    Cache,
    Build,
    Updater,
    Apps,
    Settings,
}

enum Msg {
    Log(String),
    Apps(Vec<appmgr::AppEntry>),
    Done,
}

struct RsutApp {
    tab: Tab,
    settings: config::Settings,
    log: Vec<String>,
    status: String,
    running: Option<Receiver<Msg>>,
    // Clean
    clean_path: String,
    clean_keep: usize,
    // Cache
    cache_max: String,
    cache_days: u32,
    // Build
    build_url: String,
    build_out: String,
    // Updater
    new_url: String,
    // Apps
    apps_dir: String,
    apps: Vec<appmgr::AppEntry>,
    apps_selected: Vec<bool>,
}

impl RsutApp {
    fn new() -> Self {
        let settings = config::load();
        let home = util::home_dir();
        Self {
            tab: Tab::Clean,
            cache_max: util::human_size(settings.max_cache_bytes),
            cache_days: settings.cache_days,
            settings,
            log: Vec::new(),
            status: String::new(),
            running: None,
            clean_path: home.to_string_lossy().to_string(),
            clean_keep: 1,
            build_url: String::new(),
            build_out: home.join(".rsut").join("bin").to_string_lossy().to_string(),
            new_url: String::new(),
            apps_dir: home.join(".rsut").join("bin").to_string_lossy().to_string(),
            apps: Vec::new(),
            apps_selected: Vec::new(),
        }
    }

    fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn log(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
        if self.log.len() > 500 {
            self.log.remove(0);
        }
    }

    /// Run a job on a worker thread so the UI never blocks.
    fn spawn<F>(&mut self, label: &str, job: F)
    where
        F: FnOnce(&Sender<Msg>) + Send + 'static,
    {
        if self.busy() {
            return;
        }
        let (tx, rx) = channel();
        self.log(format!("> {}", label));
        self.status = format!("{} ...", label);
        self.running = Some(rx);
        std::thread::spawn(move || {
            job(&tx);
            let _ = tx.send(Msg::Done);
        });
    }

    fn poll(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.running {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Log(line) => self.log.push(line),
                    Msg::Apps(list) => {
                        self.apps_selected = vec![false; list.len()];
                        self.apps = list;
                    }
                    Msg::Done => finished = true,
                }
            }
        }
        if self.log.len() > 500 {
            let extra = self.log.len() - 500;
            self.log.drain(0..extra);
        }
        if finished {
            self.running = None;
            self.status = "done".to_string();
        }
    }

    fn save_settings(&mut self) {
        if let Some(size) = util::parse_size(&self.cache_max) {
            self.settings.max_cache_bytes = size;
        }
        self.settings.cache_days = self.cache_days;
        config::save(&self.settings);
    }

    fn notify_user(&self, title: &str, body: &str, level: &str) {
        let note = notify::Notification {
            title: title.to_string(),
            body: body.to_string(),
            level: level.to_string(),
        };
        notify::log_notification(&note);
        if self.settings.notify_enabled {
            notify::send(&note);
        }
    }
}

impl eframe::App for RsutApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("rsut");
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Clean, "Clean");
                ui.selectable_value(&mut self.tab, Tab::Cache, "Rust cache");
                ui.selectable_value(&mut self.tab, Tab::Build, "Build");
                ui.selectable_value(&mut self.tab, Tab::Updater, "Updater");
                ui.selectable_value(&mut self.tab, Tab::Apps, "Apps");
                ui.selectable_value(&mut self.tab, Tab::Settings, "Settings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy() {
                        ui.spinner();
                    }
                    ui.label(&self.status);
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("log").resizable(true).default_height(190.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Output");
                if ui.small_button("clear").clicked() {
                    self.log.clear();
                }
            });
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    ui.monospace(line);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Clean => self.clean_tab(ui),
            Tab::Cache => self.cache_tab(ui),
            Tab::Build => self.build_tab(ui),
            Tab::Updater => self.updater_tab(ui),
            Tab::Apps => self.apps_tab(ui),
            Tab::Settings => self.settings_tab(ui),
        });
    }
}

impl RsutApp {
    fn clean_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Clean build output");
        ui.label("Removes old 'target' directories in a project tree and keeps the newest ones.");
        ui.add_space(8.0);
        egui::Grid::new("clean_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Folder");
            ui.add(egui::TextEdit::singleline(&mut self.clean_path).desired_width(560.0));
            ui.end_row();
            ui.label("Keep newest");
            ui.add(egui::DragValue::new(&mut self.clean_keep).range(0..=50));
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let run = ui
                .add_enabled(!self.busy(), egui::Button::new("Scan and clean"))
                .clicked();
            if ui.add_enabled(!self.busy(), egui::Button::new("Scan only")).clicked() {
                let path = PathBuf::from(self.clean_path.clone());
                self.spawn("scan targets", move |tx| {
                    let mut found = cleanup::rust_target_dirs(&path);
                    found.sort_by_key(|p| std::cmp::Reverse(util::modified_secs(p)));
                    let _ = tx.send(Msg::Log(format!("found {} target directories", found.len())));
                    let mut total = 0u64;
                    for dir in &found {
                        let size = util::dir_size(dir);
                        total += size;
                        let _ = tx.send(Msg::Log(format!("{}  {}", util::human_size(size), dir.display())));
                    }
                    let _ = tx.send(Msg::Log(format!("total: {}", util::human_size(total))));
                });
            }
            if run {
                let path = PathBuf::from(self.clean_path.clone());
                let keep = self.clean_keep;
                let notify_on = self.settings.notify_enabled;
                let ui_title = "Clean finished".to_string();
                self.spawn("clean targets", move |tx| {
                    let report = cleanup::clean_target_dirs(&path, keep);
                    for removed in &report.removed_paths {
                        let _ = tx.send(Msg::Log(format!("removed {}", removed)));
                    }
                    for kept in &report.kept {
                        let _ = tx.send(Msg::Log(format!("kept    {}", kept)));
                    }
                    let _ = tx.send(Msg::Log(format!(
                        "freed {} ({} removed, {} kept)",
                        util::human_size(report.freed_bytes),
                        report.removed_paths.len(),
                        report.kept.len()
                    )));
                    if notify_on {
                        notify::send(&notify::Notification {
                            title: ui_title,
                            body: format!("freed {}", util::human_size(report.freed_bytes)),
                            level: "info".to_string(),
                        });
                    }
                });
            }
        });
    }

    fn cache_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Rust cache");
        ui.label("Deletes cache entries older than the given days, then trims the cache to the size limit.");
        ui.label("Toolchains in ~/.rustup/toolchains are never touched.");
        ui.add_space(8.0);
        egui::Grid::new("cache_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Size limit");
            ui.add(egui::TextEdit::singleline(&mut self.cache_max).desired_width(160.0));
            ui.end_row();
            ui.label("Max age (days)");
            ui.add(egui::DragValue::new(&mut self.cache_days).range(0..=3650));
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.busy(), egui::Button::new("Inspect cache")).clicked() {
                self.spawn("inspect cache", |tx| {
                    let mut total = 0u64;
                    for root in cleanup::rust_cache_roots() {
                        if !root.exists() {
                            continue;
                        }
                        let size = util::dir_size(&root);
                        total += size;
                        let _ = tx.send(Msg::Log(format!("{}  {}", util::human_size(size), root.display())));
                    }
                    let _ = tx.send(Msg::Log(format!("total cache: {}", util::human_size(total))));
                });
            }
            if ui.add_enabled(!self.busy(), egui::Button::new("Clean cache")).clicked() {
                let max = util::parse_size(&self.cache_max).unwrap_or(self.settings.max_cache_bytes);
                let days = self.cache_days;
                let notify_on = self.settings.notify_enabled;
                self.settings.max_cache_bytes = max;
                self.settings.cache_days = days;
                config::save(&self.settings);
                self.spawn("clean cache", move |tx| {
                    let report = cleanup::clean_rust_caches(max, days);
                    for removed in report.removed_paths.iter().take(300) {
                        let _ = tx.send(Msg::Log(format!("removed {}", removed)));
                    }
                    let _ = tx.send(Msg::Log(format!("freed {}", util::human_size(report.freed_bytes))));
                    if notify_on {
                        notify::send(&notify::Notification {
                            title: "Cache cleaned".to_string(),
                            body: format!("freed {}", util::human_size(report.freed_bytes)),
                            level: "info".to_string(),
                        });
                    }
                });
            }
        });
    }

    fn build_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Build from GitHub");
        ui.label("Paste a repository URL: clone, scan, build, release with gh, then install the binary.");
        ui.add_space(8.0);
        egui::Grid::new("build_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Repository");
            ui.add(
                egui::TextEdit::singleline(&mut self.build_url)
                    .hint_text("https://github.com/owner/repo")
                    .desired_width(560.0),
            );
            ui.end_row();
            ui.label("Install to");
            ui.add(egui::TextEdit::singleline(&mut self.build_out).desired_width(560.0));
            ui.end_row();
        });
        ui.add_space(8.0);
        let valid = github::parse_github_url(&self.build_url).is_some();
        if !valid && !self.build_url.trim().is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, "not a GitHub repository URL");
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.busy() && valid, egui::Button::new("Build and install")).clicked() {
                let url = self.build_url.trim().to_string();
                let out = PathBuf::from(self.build_out.trim());
                let settings = self.settings.clone();
                let notify_on = settings.notify_enabled;
                self.spawn("build", move |tx| {
                    let name = github::repo_name(&url);
                    let dest = util::home_dir().join(".rsut").join("repos").join(&name);
                    let project = match github::clone_or_pull(&url, &dest) {
                        Ok(project) => project,
                        Err(error) => {
                            let _ = tx.send(Msg::Log(format!("clone failed: {}", error)));
                            return;
                        }
                    };
                    let _ = tx.send(Msg::Log(format!("cloned into {}", project.display())));
                    let scan = security::scan_repo(&project);
                    if !scan.safe {
                        for item in &scan.removed_snippets {
                            let _ = tx.send(Msg::Log(format!("risky: {}", item)));
                        }
                        match settings.unsafe_code_policy.as_str() {
                            "ignore" => {
                                let _ = tx.send(Msg::Log("unsafe code ignored by policy".to_string()));
                            }
                            "abort" => {
                                let _ = tx.send(Msg::Log("build aborted (policy = abort)".to_string()));
                                if notify_on {
                                    notify::send(&notify::Notification {
                                        title: "Build aborted".to_string(),
                                        body: format!("{} contains unsafe code", name),
                                        level: "warning".to_string(),
                                    });
                                }
                                return;
                            }
                            _ => {
                                let _ = security::quarantine_risky(&project, &scan);
                                let _ = tx.send(Msg::Log("risky files quarantined".to_string()));
                            }
                        }
                    }
                    let _ = tx.send(Msg::Log("building...".to_string()));
                    let result = github::build_project(&project);
                    for line in result.output.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev() {
                        let _ = tx.send(Msg::Log(line.to_string()));
                    }
                    if !result.success {
                        let _ = tx.send(Msg::Log("build failed".to_string()));
                        if notify_on {
                            notify::send(&notify::Notification {
                                title: "Build failed".to_string(),
                                body: format!("{} build failed", name),
                                level: "error".to_string(),
                            });
                        }
                        return;
                    }
                    if let Some(binary) = result.binary {
                        match github::copy_binary_to_folder(&binary, &out) {
                            Ok(target) => {
                                let _ = tx.send(Msg::Log(format!("installed {}", target.display())));
                            }
                            Err(error) => {
                                let _ = tx.send(Msg::Log(format!("install failed: {}", error)));
                            }
                        }
                        let tag = format!("v{}", util::now_secs());
                        match github::github_release(&url, &tag, &binary) {
                            Ok(info) => {
                                let _ = tx.send(Msg::Log(format!("release: {}", info)));
                            }
                            Err(error) => {
                                let _ = tx.send(Msg::Log(format!("release skipped: {}", error)));
                            }
                        }
                        if notify_on {
                            notify::send(&notify::Notification {
                                title: "Build finished".to_string(),
                                body: format!("{} built and installed", name),
                                level: "info".to_string(),
                            });
                        }
                    }
                });
            }
        });
    }

    fn updater_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Updater");
        ui.label("Checks every repository below and installs new commits automatically.");
        ui.label("A repository with dangerous code is never built: it is quarantined and you are notified.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_url)
                    .hint_text("https://github.com/owner/repo")
                    .desired_width(460.0),
            );
            let valid = github::parse_github_url(&self.new_url).is_some();
            if ui.add_enabled(valid && !self.busy(), egui::Button::new("Watch")).clicked() {
                let url = self.new_url.trim().to_string();
                if !self.settings.github_urls.contains(&url) {
                    self.settings.github_urls.push(url);
                    config::save(&self.settings);
                }
                self.new_url.clear();
            }
            if ui.add_enabled(!self.busy() && !self.settings.github_urls.is_empty(), egui::Button::new("Check now")).clicked() {
                let settings = self.settings.clone();
                self.spawn("check updates", move |tx| {
                    scheduler::check_all(&settings, &|message| {
                        let _ = tx.send(Msg::Log(message));
                    });
                });
            }
        });
        ui.add_space(8.0);
        let mut remove: Option<usize> = None;
        for (index, url) in self.settings.github_urls.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("x").clicked() {
                    remove = Some(index);
                }
                ui.monospace(url);
            });
        }
        if let Some(index) = remove {
            self.settings.github_urls.remove(index);
            config::save(&self.settings);
        }
        if self.settings.github_urls.is_empty() {
            ui.weak("no repositories yet");
        }
        ui.add_space(8.0);
        let mut auto = self.settings.auto_update;
        if ui.checkbox(&mut auto, "build and install automatically when a new commit appears").changed() {
            self.settings.auto_update = auto;
            config::save(&self.settings);
        }
    }

    fn apps_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Installed apps");
        ui.label("List the contents of an install folder and delete what you no longer use.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.apps_dir).desired_width(520.0));
            if ui.add_enabled(!self.busy(), egui::Button::new("Load")).clicked() {
                let dir = PathBuf::from(self.apps_dir.clone());
                self.spawn("load apps", move |tx| {
                    let list = appmgr::list_apps(&[dir]);
                    let _ = tx.send(Msg::Log(format!("found {} entries", list.len())));
                    let _ = tx.send(Msg::Apps(list));
                });
            }
        });
        ui.add_space(8.0);
        if !self.apps.is_empty() {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                egui::Grid::new("apps_grid").num_columns(4).striped(true).show(ui, |ui| {
                    ui.strong("Delete");
                    ui.strong("Name");
                    ui.strong("Size");
                    ui.strong("Path");
                    ui.end_row();
                    for index in 0..self.apps.len() {
                        let name = self.apps[index].name.clone();
                        let size = self.apps[index].size;
                        let path = self.apps[index].path.display().to_string();
                        if let Some(flag) = self.apps_selected.get_mut(index) {
                            ui.checkbox(flag, "");
                        }
                        ui.label(name);
                        ui.label(util::human_size(size));
                        ui.weak(path);
                        ui.end_row();
                    }
                });
            });
            ui.add_space(8.0);
            let selected: Vec<appmgr::AppEntry> = self
                .apps
                .iter()
                .zip(self.apps_selected.iter())
                .filter(|(_, selected)| **selected)
                .map(|(app, _)| app.clone())
                .collect();
            if ui
                .add_enabled(!self.busy() && !selected.is_empty(), egui::Button::new("Delete selected"))
                .clicked()
            {
                let keep: Vec<String> = self
                    .apps
                    .iter()
                    .zip(self.apps_selected.iter())
                    .filter(|(_, selected)| !**selected)
                    .map(|(app, _)| app.name.clone())
                    .collect();
                let report = appmgr::delete_apps(&self.apps, &keep);
                for removed in &report.removed_paths {
                    self.log(format!("deleted {}", removed));
                }
                self.log(format!("freed {}", util::human_size(report.freed_bytes)));
                let dir = PathBuf::from(self.apps_dir.clone());
                self.apps.clear();
                self.apps_selected.clear();
                self.spawn("reload apps", move |tx| {
                    let _ = tx.send(Msg::Apps(appmgr::list_apps(&[dir])));
                });
            }
        }
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.label(format!("stored in {}", config::state_file().display()));
        ui.add_space(8.0);
        let mut changed = false;
        egui::Grid::new("settings_grid").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
            ui.label("Cache size limit");
            changed |= ui
                .add(egui::TextEdit::singleline(&mut self.cache_max).desired_width(160.0))
                .changed();
            ui.end_row();
            ui.label("Cache max age (days)");
            changed |= ui
                .add(egui::DragValue::new(&mut self.cache_days).range(0..=3650))
                .changed();
            ui.end_row();
            ui.label("Check interval (minutes)");
            changed |= ui
                .add(egui::DragValue::new(&mut self.settings.check_interval_minutes).range(1..=10080))
                .changed();
            ui.end_row();
            ui.label("Auto update");
            changed |= ui.checkbox(&mut self.settings.auto_update, "build and install new commits").changed();
            ui.end_row();
            ui.label("Unsafe code");
            for (value, label) in [
                ("quarantine", "quarantine and build"),
                ("abort", "abort build"),
                ("ignore", "ignore"),
            ] {
                changed |= ui
                    .radio_value(&mut self.settings.unsafe_code_policy, value.to_string(), label)
                    .changed();
            }
            ui.end_row();
            ui.label("Notifications");
            changed |= ui.checkbox(&mut self.settings.notify_enabled, "desktop notifications").changed();
            ui.end_row();
        });
        if changed {
            self.save_settings();
        }
        ui.add_space(12.0);
        if ui.button("Test notification").clicked() {
            self.notify_user("rsut", "Notifications are working", "info");
            self.log("notification sent");
        }
        ui.add_space(6.0);
        if ui.button("Reveal config file").clicked() {
            let _ = util::open_url(&format!("file://{}", config::state_file().display()));
        }
    }
}
