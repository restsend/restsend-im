//! CPUI view and controller for the RestSend Server Launcher.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::{
    App, AppControl, Appearance, Bitmap, Color, CursorIcon, FileDialog, FontWeight, IconName,
    Locale, Options, Sizing, Style, ToastPosition, Ui,
};

use crate::config::{generate_token, LauncherConfig};
use crate::ops::{self, BackupInfo, RestoreOutcome, StatusSnapshot};
use crate::platform;
use crate::theme::{cpui_theme, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Server,
    Wizard,
    Backup,
    Admin,
    Logs,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::Dashboard,
        Tab::Server,
        Tab::Wizard,
        Tab::Backup,
        Tab::Admin,
        Tab::Logs,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Server => "Server Config",
            Tab::Wizard => "Deploy Wizard",
            Tab::Backup => "Backup & Migration",
            Tab::Admin => "Admin Account",
            Tab::Logs => "Logs",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Dashboard => "Monitor the server process, health and runtime statistics",
            Tab::Server => "Edit and persist backend environment configuration",
            Tab::Wizard => "Build, start, verify and initialize an administrator in one step",
            Tab::Backup => "Create/restore backups and run database migrations",
            Tab::Admin => "Initialize or manage RestSend administrator accounts",
            Tab::Logs => "Tail the server log and launcher activity",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Tab::Dashboard => IconName::Home,
            Tab::Server => IconName::Server,
            Tab::Wizard => IconName::Rocket,
            Tab::Backup => IconName::Archive,
            Tab::Admin => IconName::Shield,
            Tab::Logs => IconName::Terminal,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum WizardStage {
    Idle,
    Building,
    Starting,
    WaitingHealth { started: Instant },
    InitializingAdmin,
    Done,
    Failed(String),
}

enum WorkerEvent {
    BuildDone {
        for_wizard: bool,
        result: Result<String, String>,
    },
    BackupDone(Result<BackupInfo, String>),
    RestoreDone(Result<RestoreOutcome, String>),
    MigrateDone(Result<String, String>),
    AdminInitDone {
        for_wizard: bool,
        result: Result<(String, String), String>,
    },
    AdminLoginDone(Result<String, String>),
    AdminUpdateDone(Result<String, String>),
    AdminCreateDone(Result<String, String>),
}

#[derive(Default)]
struct ProbeState {
    base_url: String,
    token: String,
}

pub struct LauncherApp {
    config: LauncherConfig,
    tab: Tab,
    dark: bool,
    applied_dark: Option<bool>,
    child: Option<Child>,
    server_started: Option<Instant>,
    status: Arc<Mutex<StatusSnapshot>>,
    probe: Arc<Mutex<ProbeState>>,
    poller_started: bool,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
    busy_build: bool,
    busy_backup: bool,
    busy_restore: bool,
    busy_migrate: bool,
    busy_admin: bool,
    notice: Option<(String, bool)>,
    activity: Vec<String>,
    backups: Vec<BackupInfo>,
    selected_backup: String,
    restore_config: bool,
    confirm_restore: bool,
    log_text: String,
    log_refresh: Instant,
    log_size: u64,
    wizard_stage: WizardStage,
    wizard_log: Vec<String>,
    admin_token: String,
    admin_password: String,
    admin_display: String,
    new_admin_user: String,
    new_admin_display: String,
    new_admin_password: String,
    new_password: String,
    last_migration_output: String,
}

impl LauncherApp {
    pub fn new() -> Self {
        let config = LauncherConfig::load();
        let (tx, rx) = mpsc::channel();
        let base_url = config.base_url();
        let mut app = Self {
            config,
            tab: Tab::Dashboard,
            dark: true,
            applied_dark: None,
            child: None,
            server_started: None,
            status: Arc::new(Mutex::new(StatusSnapshot::default())),
            probe: Arc::new(Mutex::new(ProbeState {
                base_url,
                token: String::new(),
            })),
            poller_started: false,
            tx,
            rx,
            busy_build: false,
            busy_backup: false,
            busy_restore: false,
            busy_migrate: false,
            busy_admin: false,
            notice: None,
            activity: Vec::new(),
            backups: Vec::new(),
            selected_backup: String::new(),
            restore_config: false,
            confirm_restore: false,
            log_text: String::new(),
            log_refresh: Instant::now() - Duration::from_secs(2),
            log_size: 0,
            wizard_stage: WizardStage::Idle,
            wizard_log: Vec::new(),
            admin_token: String::new(),
            admin_password: String::new(),
            admin_display: String::new(),
            new_admin_user: String::new(),
            new_admin_display: String::new(),
            new_admin_password: String::new(),
            new_password: String::new(),
            last_migration_output: String::new(),
        };
        app.admin_display = app.config.admin_display_name.clone();
        app.backups = ops::list_backups(&app.config.backup_dir);
        if let Some(first) = app.backups.first() {
            app.selected_backup = first.path.clone();
        }
        app
    }

    fn log_activity(&mut self, line: impl Into<String>) {
        let line = format!("[{}] {}", chrono::Local::now().format("%H:%M:%S"), line.into());
        self.activity.push(line);
        if self.activity.len() > 400 {
            self.activity.drain(..self.activity.len() - 400);
        }
    }

    fn notify(&mut self, message: impl Into<String>, ok: bool) {
        self.notice = Some((message.into(), ok));
    }

    fn update_probe(&self) {
        if let Ok(mut probe) = self.probe.lock() {
            probe.base_url = self.config.base_url();
            probe.token = if !self.admin_token.trim().is_empty() {
                self.admin_token.clone()
            } else {
                self.config.openapi_token.clone()
            };
        }
    }

    fn start_status_poller(&mut self, waker: cpui::Waker) {
        if self.poller_started {
            return;
        }
        self.poller_started = true;
        let status = self.status.clone();
        let probe = self.probe.clone();
        let _ = std::thread::Builder::new()
            .name("restsend-launcher-status".into())
            .spawn(move || loop {
                let (base_url, token) = {
                    let guard = probe.lock().unwrap_or_else(|e| e.into_inner());
                    (guard.base_url.clone(), guard.token.clone())
                };
                let token = if token.trim().is_empty() {
                    None
                } else {
                    Some(token.as_str())
                };
                let snapshot = ops::probe_status(&base_url, token);
                if let Ok(mut guard) = status.lock() {
                    *guard = snapshot;
                }
                waker.wake();
                std::thread::sleep(Duration::from_millis(1500));
            });
    }

    fn spawn_worker<F>(&mut self, name: &'static str, f: F)
    where
        F: FnOnce() -> WorkerEvent + Send + 'static,
    {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let event = f();
                let _ = tx.send(event);
            });
    }

    fn start_server_internal(&mut self) -> Result<(), String> {
        if let Some(child) = &mut self.child {
            if child.try_wait().ok().flatten().is_none() {
                return Err("server process is already running".into());
            }
            self.child = None;
        }
        let (child, log_path) = ops::spawn_server(&self.config)?;
        self.log_activity(format!(
            "Started server pid {} (log: {})",
            child.id(),
            log_path.display()
        ));
        self.child = Some(child);
        self.server_started = Some(Instant::now());
        self.log_refresh = Instant::now() - Duration::from_secs(2);
        Ok(())
    }

    fn stop_server_internal(&mut self) -> Result<(), String> {
        if let Some(mut child) = self.child.take() {
            let pid = child.id();
            let _ = ops::stop_server(&mut child);
            self.activity
                .push(format!("[{}] Stopped server pid {pid}", chrono::Local::now().format("%H:%M:%S")));
            self.server_started = None;
            Ok(())
        } else {
            Err("server is not running".into())
        }
    }

    fn restart_server_internal(&mut self) -> Result<(), String> {
        if self.child.is_some() {
            let _ = self.stop_server_internal();
            std::thread::sleep(Duration::from_millis(350));
        }
        self.start_server_internal()
    }

    fn refresh_backups(&mut self) {
        self.backups = ops::list_backups(&self.config.backup_dir);
        if self.selected_backup.is_empty() {
            if let Some(first) = self.backups.first() {
                self.selected_backup = first.path.clone();
            }
        }
    }

    fn poll_workers(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle_worker_event(event);
        }
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.log_activity(format!("Server exited with status {status}"));
                    self.notify(format!("Server exited: {status}"), false);
                    self.child = None;
                    self.server_started = None;
                }
                Ok(None) => {}
                Err(error) => {
                    self.log_activity(format!("Server wait error: {error}"));
                }
            }
        }
    }

    fn handle_worker_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::BuildDone { for_wizard, result } => {
                self.busy_build = false;
                match result {
                    Ok(output) => {
                        self.log_activity("Server build completed");
                        if !output.trim().is_empty() {
                            self.wizard_log.push(tail_lines(&output, 20));
                        }
                        if for_wizard {
                            self.wizard_log_push("Build finished; starting server");
                            match self.start_server_internal() {
                                Ok(()) => {
                                    self.wizard_stage = WizardStage::WaitingHealth {
                                        started: Instant::now(),
                                    };
                                }
                                Err(error) => {
                                    self.wizard_stage = WizardStage::Failed(error.clone());
                                    self.notify(error, false);
                                }
                            }
                        } else {
                            self.notify("Server build completed", true);
                        }
                    }
                    Err(error) => {
                        self.log_activity(format!("Build failed: {error}"));
                        if for_wizard {
                            self.wizard_stage = WizardStage::Failed(error.clone());
                            self.wizard_log.push(error.clone());
                        }
                        self.notify(format!("Build failed: {}", first_line(&error)), false);
                    }
                }
            }
            WorkerEvent::BackupDone(result) => {
                self.busy_backup = false;
                match result {
                    Ok(info) => {
                        self.log_activity(format!("Backup created: {}", info.path));
                        self.selected_backup = info.path.clone();
                        self.refresh_backups();
                        self.notify(format!("Backup created: {}", info.path), true);
                    }
                    Err(error) => self.notify(format!("Backup failed: {error}"), false),
                }
            }
            WorkerEvent::RestoreDone(result) => {
                self.busy_restore = false;
                self.confirm_restore = false;
                match result {
                    Ok(outcome) => {
                        if let Some(cfg) = outcome.restored_config {
                            self.config = cfg;
                            self.admin_display = self.config.admin_display_name.clone();
                            self.update_probe();
                        }
                        self.log_activity(format!("Restore completed: {}", outcome.message));
                        self.notify("Backup restored", true);
                    }
                    Err(error) => self.notify(format!("Restore failed: {error}"), false),
                }
            }
            WorkerEvent::MigrateDone(result) => {
                self.busy_migrate = false;
                match result {
                    Ok(output) => {
                        self.last_migration_output = output;
                        self.log_activity("Database migration completed");
                        self.notify("Database migration completed", true);
                    }
                    Err(error) => {
                        self.last_migration_output = error.clone();
                        self.log_activity(format!("Migration failed: {error}"));
                        self.notify(format!("Migration failed: {}", first_line(&error)), false);
                    }
                }
            }
            WorkerEvent::AdminInitDone {
                for_wizard,
                result,
            } => {
                self.busy_admin = false;
                match result {
                    Ok((message, token)) => {
                        if !token.is_empty() {
                            self.admin_token = token;
                            self.update_probe();
                        }
                        self.log_activity(message.clone());
                        if for_wizard {
                            self.wizard_log_push(message.clone());
                            self.wizard_stage = WizardStage::Done;
                            self.notify(message, true);
                        } else {
                            self.notify(message, true);
                        }
                    }
                    Err(error) => {
                        self.log_activity(format!("Admin operation failed: {error}"));
                        if for_wizard {
                            self.wizard_log.push(error.clone());
                            self.wizard_stage = WizardStage::Failed(error.clone());
                        }
                        self.notify(format!("Admin operation failed: {error}"), false);
                    }
                }
            }
            WorkerEvent::AdminLoginDone(result) => {
                self.busy_admin = false;
                match result {
                    Ok(token) => {
                        self.admin_token = token;
                        self.update_probe();
                        self.notify("Signed in as administrator", true);
                        self.log_activity("Administrator login succeeded");
                    }
                    Err(error) => self.notify(format!("Admin login failed: {error}"), false),
                }
            }
            WorkerEvent::AdminUpdateDone(result) => {
                self.busy_admin = false;
                match result {
                    Ok(message) => {
                        self.config.admin_display_name = self.admin_display.clone();
                        let _ = self.config.save();
                        self.new_password.clear();
                        self.notify(message.clone(), true);
                        self.log_activity(message);
                    }
                    Err(error) => self.notify(format!("Update failed: {error}"), false),
                }
            }
            WorkerEvent::AdminCreateDone(result) => {
                self.busy_admin = false;
                match result {
                    Ok(message) => {
                        self.notify(message.clone(), true);
                        self.log_activity(message);
                        self.new_admin_user.clear();
                        self.new_admin_password.clear();
                        self.new_admin_display.clear();
                    }
                    Err(error) => self.notify(format!("Create admin failed: {error}"), false),
                }
            }
        }
    }

    fn wizard_log_push(&mut self, line: impl Into<String>) {
        self.wizard_log.push(format!(
            "[{}] {}",
            chrono::Local::now().format("%H:%M:%S"),
            line.into()
        ));
    }

    fn wizard_tick(&mut self) {
        let status = self
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        match &self.wizard_stage {
            WizardStage::WaitingHealth { started } => {
                if self.child.is_none() && started.elapsed() > Duration::from_secs(1) {
                    let message = self
                        .status
                        .lock()
                        .ok()
                        .and_then(|s| s.error.clone())
                        .unwrap_or_else(|| "server process exited during startup".into());
                    self.wizard_stage = WizardStage::Failed(message.clone());
                    self.wizard_log.push(message);
                    return;
                }
                if status.online {
                    self.wizard_log_push("Health check passed; configuring administrator");
                    self.wizard_stage = WizardStage::InitializingAdmin;
                    self.busy_admin = true;
                    let cfg = self.config.clone();
                    let password = self.admin_password.clone();
                    let display = self.admin_display.clone();
                    self.spawn_worker("launcher-wizard-admin", move || {
                        let result = wizard_admin_step(&cfg, &display, &password);
                        WorkerEvent::AdminInitDone {
                            for_wizard: true,
                            result,
                        }
                    });
                } else if started.elapsed() > Duration::from_secs(50) {
                    self.wizard_stage = WizardStage::Failed(
                        "server did not become healthy within 50 seconds".into(),
                    );
                }
            }
            WizardStage::Idle | WizardStage::Done | WizardStage::Failed(_) => {}
            _ => {}
        }
    }

    fn start_wizard(&mut self) {
        self.config.normalize();
        if !self.admin_display.trim().is_empty() {
            self.config.admin_display_name = self.admin_display.trim().to_string();
        }
        if let Err(error) = self.config.save() {
            self.wizard_stage = WizardStage::Failed(error.clone());
            self.notify(error, false);
            return;
        }
        let _ = std::fs::create_dir_all(self.config.data_dir.trim());
        if let Some(parent) = std::path::Path::new(self.config.log_file.trim()).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::create_dir_all(self.config.backup_dir.trim());
        self.wizard_log.clear();
        self.wizard_log_push(format!(
            "Deploying to {} (data {})",
            self.config.base_url(),
            self.config.data_dir
        ));
        if self.child.is_some() {
            self.wizard_log_push("Stopping previous managed server process");
            let _ = self.stop_server_internal();
            std::thread::sleep(Duration::from_millis(300));
        }
        let binary_present = self.config.resolve_server_binary().is_some();
        if self.config.build_before_deploy || !binary_present {
            self.busy_build = true;
            self.wizard_stage = WizardStage::Building;
            self.wizard_log_push("Building restsend-backend (cargo build --release)…");
            let root = PathBuf::from(self.config.project_root.trim());
            self.spawn_worker("launcher-wizard-build", move || WorkerEvent::BuildDone {
                for_wizard: true,
                result: ops::build_server(&root),
            });
        } else {
            self.wizard_stage = WizardStage::Starting;
            match self.start_server_internal() {
                Ok(()) => {
                    self.wizard_log_push(format!("Server process started (pid {:?})", self.child.as_ref().map(|c| c.id())));
                    self.wizard_stage = WizardStage::WaitingHealth {
                        started: Instant::now(),
                    };
                }
                Err(error) => {
                    self.wizard_stage = WizardStage::Failed(error.clone());
                    self.wizard_log.push(error);
                }
            }
        }
    }
}

fn wizard_admin_step(
    cfg: &LauncherConfig,
    display_name: &str,
    password: &str,
) -> Result<(String, String), String> {
    let base = cfg.base_url();
    let user = cfg.admin_user_or_default();
    let (initialized, count) = ops::fetch_bootstrap(&base)?;
    if !initialized || count == 0 {
        if password.is_empty() {
            return Err("admin password is required to initialize the first superuser".into());
        }
        let token = ops::bootstrap_admin(
            &base,
            &cfg.bootstrap_token,
            user,
            if display_name.trim().is_empty() {
                user
            } else {
                display_name.trim()
            },
            password,
        )?;
        Ok((format!("Initialized administrator '{user}'"), token))
    } else if !password.is_empty() {
        let token = ops::admin_login(&base, user, password)?;
        Ok((format!("Signed in as administrator '{user}'"), token))
    } else {
        Ok((
            "Administrator already exists; enter an admin password to sign in".into(),
            String::new(),
        ))
    }
}

fn first_line(text: &str) -> &str {
    text.lines().find(|line| !line.trim().is_empty()).unwrap_or(text).trim()
}

fn tail_lines(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(max)..].join("\n")
}

fn sync_visuals(ui: &mut Ui<'_>, app: &mut LauncherApp) {
    if app.applied_dark != Some(app.dark) {
        ui.set_themes(cpui_theme(false), cpui_theme(true));
        ui.set_appearance(if app.dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        ui.set_locale(Locale::en());
        app.applied_dark = Some(app.dark);
    }
}

impl App for LauncherApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
        }
        self.poll_workers();
        self.wizard_tick();
        self.update_probe();
        if self.log_refresh.elapsed() > Duration::from_millis(500) {
            self.log_refresh = Instant::now();
            let path = PathBuf::from(self.config.log_file.trim());
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size != self.log_size || self.log_text.is_empty() {
                self.log_size = size;
                self.log_text = ops::tail_file(&path, 64 * 1024);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        sync_visuals(ui, self);
        ui.set_toast_position(ToastPosition::TopCenter);
        self.start_status_poller(ui.waker());
        self.update_probe();

        // File dialogs
        if let Some(paths) = ui.file_dialog_result("launcher-project") {
            if let Some(path) = paths.first() {
                self.config.project_root = path.to_string_lossy().to_string();
            }
        }
        if let Some(paths) = ui.file_dialog_result("launcher-binary") {
            if let Some(path) = paths.first() {
                self.config.server_binary = path.to_string_lossy().to_string();
            }
        }
        if let Some(paths) = ui.file_dialog_result("launcher-workdir") {
            if let Some(path) = paths.first() {
                self.config.working_dir = path.to_string_lossy().to_string();
            }
        }
        if let Some(paths) = ui.file_dialog_result("launcher-data") {
            if let Some(path) = paths.first() {
                let data = path.to_string_lossy().to_string();
                self.config.data_dir = data.clone();
                let root = PathBuf::from(&data);
                if self.config.log_file.trim().is_empty()
                    || self.config.log_file.starts_with(&self.config.data_dir)
                    || !self.config.log_file.contains("restsend-backend.log")
                {
                    self.config.log_file = root
                        .join("logs")
                        .join("restsend-backend.log")
                        .to_string_lossy()
                        .to_string();
                }
                self.config.database_url = format!(
                    "sqlite://{}?mode=rwc",
                    root.join("restsend-server.db").to_string_lossy()
                );
                self.config.backup_dir = root.join("backups").to_string_lossy().to_string();
                self.config.env_file = root.join("server.env").to_string_lossy().to_string();
            }
        }
        if let Some(paths) = ui.file_dialog_result("launcher-backup-dir") {
            if let Some(path) = paths.first() {
                self.config.backup_dir = path.to_string_lossy().to_string();
                self.refresh_backups();
            }
        }
        if let Some(paths) = ui.file_dialog_result("launcher-backup-pick") {
            if let Some(path) = paths.first() {
                self.selected_backup = path.to_string_lossy().to_string();
                self.confirm_restore = false;
            }
        }

        let p = Palette::of(self.dark);
        let mut cfg = self.config.clone();
        let mut admin_password = self.admin_password.clone();
        let mut admin_display = self.admin_display.clone();
        let mut admin_token_present = !self.admin_token.is_empty();
        let mut new_admin_user = self.new_admin_user.clone();
        let mut new_admin_display = self.new_admin_display.clone();
        let mut new_admin_password = self.new_admin_password.clone();
        let mut new_password = self.new_password.clone();
        let mut selected_backup = self.selected_backup.clone();
        let mut restore_config = self.restore_config;
        let mut confirm_restore = self.confirm_restore;
        let mut log_text = self.log_text.clone();
        let mut activity = self.activity.clone();
        let mut wizard_log = self.wizard_log.clone();
        let wizard_stage = self.wizard_stage.clone();

        let status = self
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();

        let mut action = UiAction::default();

        // Root
        let (w, h) = ui.window_size();
        ui.row().w(w).h(h).gap(0.0).bg(p.bg).children(|ui| {
            // Sidebar
            ui.column()
                .w(218.0)
                .h_fill()
                .bg(p.rail)
                .px(14.0)
                .py(18.0)
                .justify_between()
                .children(|ui| {
                    ui.column().w_fill().gap(18.0).children(|ui| {
                        ui.row().items_center().gap(10.0).children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(36.0, 36.0)
                                    .items_center()
                                    .justify_center()
                                    .bg(p.rail_ink.alpha(0.12))
                                    .rounded(11.0),
                            )
                            .children(|ui| {
                                ui.icon(IconName::Server)
                                    .size(18.0)
                                    .text_color(p.rail_ink);
                            });
                            ui.column().gap(1.0).children(|ui| {
                                ui.text("RestSend Launcher")
                                    .text_size(14.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.rail_ink);
                                ui.text("Server operations console")
                                    .text_size(9.5)
                                    .text_color(p.rail_ink.alpha(0.55));
                            });
                        });
                        ui.column().w_fill().gap(3.0).children(|ui| {
                            for tab in Tab::ALL {
                                let active = self.tab == tab;
                                let (_, resp) = ui
                                    .container(
                                        Style::row()
                                            .w_fill()
                                            .h(38.0)
                                            .px(10.0)
                                            .gap(9.0)
                                            .items_center()
                                            .rounded(10.0)
                                            .bg(if active {
                                                p.rail_ink.alpha(0.14)
                                            } else {
                                                Color::hex(0x000000).alpha(0.0)
                                            }),
                                    )
                                    .children_with_response(|ui| {
                                        ui.icon(tab.icon())
                                            .size(16.0)
                                            .text_color(if active {
                                                p.rail_ink
                                            } else {
                                                p.rail_ink.alpha(0.62)
                                            });
                                        ui.text(tab.title())
                                            .text_size(12.5)
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if active {
                                                p.rail_ink
                                            } else {
                                                p.rail_ink.alpha(0.72)
                                            });
                                    });
                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if resp.clicked() {
                                    action.tab = Some(tab);
                                }
                            }
                        });
                    });
                    ui.column().w_fill().gap(10.0).children(|ui| {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(10.0)
                                .gap(4.0)
                                .bg(p.rail_ink.alpha(0.08))
                                .rounded(11.0),
                        )
                        .children(|ui| {
                            ui.row().items_center().gap(6.0).children(|ui| {
                                ui.container(
                                    Style::row()
                                        .size(8.0, 8.0)
                                        .rounded(4.0)
                                        .bg(if status.online {
                                            p.accent
                                        } else if self.child.is_some() {
                                            p.amber
                                        } else {
                                            p.danger
                                        }),
                                );
                                ui.text(if status.online {
                                    "Server online"
                                } else if self.child.is_some() {
                                    "Server starting"
                                } else {
                                    "Server offline"
                                })
                                .text_size(11.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.rail_ink);
                            });
                            ui.text(cfg.base_url())
                                .text_size(10.0)
                                .text_color(p.rail_ink.alpha(0.62))
                                .truncate();
                        });
                        ui.row().items_center().gap(5.0).children(|ui| {
                            if launcher_button(
                                ui,
                                if self.dark { IconName::Sun } else { IconName::Moon },
                                if self.dark { "Light theme" } else { "Dark theme" },
                                &p,
                            ) {
                                action.toggle_theme = true;
                            }
                        });
                        ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .text_size(9.5)
                            .text_color(p.rail_ink.alpha(0.45));
                    });
                });

            // Main
            ui.column()
                .w(Sizing::FILL)
                .h_fill()
                .bg(p.bg)
                .gap(0.0)
                .children(|ui| {
                    // Header
                    ui.row()
                        .w_fill()
                        .h(74.0)
                        .px(26.0)
                        .items_center()
                        .justify_between()
                        .bg(p.surface)
                        .children(|ui| {
                            ui.column().gap(2.0).children(|ui| {
                                ui.text(self.tab.title())
                                    .text_size(21.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                ui.text(self.tab.subtitle())
                                    .text_size(11.5)
                                    .text_color(p.muted);
                            });
                            ui.row().items_center().gap(7.0).children(|ui| {
                                let running = self.child.is_some();
                                if ui
                                    .button(if self.busy_build { "Building…" } else { "Build" })
                                    .outline()
                                    .small()
                                    .icon(IconName::Wrench)
                                    .loading(self.busy_build)
                                    .disabled(self.busy_build)
                                    .clicked()
                                {
                                    action.build = true;
                                }
                                if !running {
                                    if ui
                                        .button("Start")
                                        .primary()
                                        .small()
                                        .icon(IconName::Play)
                                        .disabled(status.online || self.child.is_some())
                                        .clicked()
                                    {
                                        action.start = true;
                                    }
                                } else {
                                    if ui
                                        .button("Restart")
                                        .outline()
                                        .small()
                                        .icon(IconName::Refresh)
                                        .clicked()
                                    {
                                        action.restart = true;
                                    }
                                    if ui
                                        .button("Stop")
                                        .danger()
                                        .small()
                                        .icon(IconName::Stop)
                                        .clicked()
                                    {
                                        action.stop = true;
                                    }
                                }
                                if ui
                                    .button("Open Admin")
                                    .outline()
                                    .small()
                                    .icon(IconName::ExternalLink)
                                    .clicked()
                                {
                                    action.open_admin = true;
                                }
                            });
                        });
                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                    if let Some((message, ok)) = &self.notice {
                        let notice_bg = if *ok { p.accent_soft } else { p.danger.alpha(0.12) };
                        let notice_ink = if *ok { p.accent_strong } else { p.danger };
                        ui.container(
                            Style::row()
                                .w_fill()
                                .px(26.0)
                                .py(6.0)
                                .items_center()
                                .gap(8.0)
                                .bg(notice_bg),
                        )
                        .children(|ui| {
                            ui.icon(if *ok { IconName::Check } else { IconName::Alert })
                                .size(14.0)
                                .text_color(notice_ink);
                            ui.text(message)
                                .text_size(11.5)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(notice_ink)
                                .w_fill()
                                .truncate();
                            if ui.button("Dismiss").ghost().small().clicked() {
                                action.dismiss_notice = true;
                            }
                        });
                    }
                    ui.scroll()
                        .w_fill()
                        .h_fill()
                        .children(|ui| {
                            ui.column()
                                .w_fill()
                                .p(24.0)
                                .gap(16.0)
                                .children(|ui| match self.tab {
                                    Tab::Dashboard => {
                                        dashboard_tab(
                                            ui,
                                            &p,
                                            &mut cfg,
                                            self.child.as_ref(),
                                            self.server_started,
                                            &status,
                                            &mut action,
                                        );
                                    }
                                    Tab::Server => {
                                        server_tab(ui, &p, &mut cfg, &mut action);
                                    }
                                    Tab::Wizard => {
                                        wizard_tab(
                                            ui,
                                            &p,
                                            &mut cfg,
                                            &mut admin_password,
                                            &mut admin_display,
                                            &wizard_stage,
                                            &mut wizard_log,
                                            &status,
                                            self.child.as_ref(),
                                            self.busy_build,
                                            self.busy_admin,
                                            &mut action,
                                        );
                                    }
                                    Tab::Backup => {
                                        backup_tab(
                                            ui,
                                            &p,
                                            &mut cfg,
                                            &self.backups,
                                            &mut selected_backup,
                                            &mut restore_config,
                                            &mut confirm_restore,
                                            &mut log_text,
                                            &self.last_migration_output,
                                            self.busy_backup,
                                            self.busy_restore,
                                            self.busy_migrate,
                                            &mut action,
                                        );
                                    }
                                    Tab::Admin => {
                                        admin_tab(
                                            ui,
                                            &p,
                                            &mut cfg,
                                            &status,
                                            &mut admin_password,
                                            &mut admin_display,
                                            &mut admin_token_present,
                                            &mut new_admin_user,
                                            &mut new_admin_display,
                                            &mut new_admin_password,
                                            &mut new_password,
                                            self.busy_admin,
                                            &mut action,
                                        );
                                    }
                                    Tab::Logs => {
                                        logs_tab(
                                            ui,
                                            &p,
                                            &cfg,
                                            &log_text,
                                            &mut activity,
                                            &mut action,
                                        );
                                    }
                                });
                        });
                });
        });

        self.config = cfg;
        self.admin_password = admin_password;
        self.admin_display = admin_display;
        self.new_admin_user = new_admin_user;
        self.new_admin_display = new_admin_display;
        self.new_admin_password = new_admin_password;
        self.new_password = new_password;
        self.selected_backup = selected_backup;
        self.restore_config = restore_config;
        self.confirm_restore = confirm_restore;
        self.log_text = log_text;
        self.activity = activity;
        self.wizard_log = wizard_log;
        self.wizard_stage = wizard_stage;
        self.update_probe();

        // Apply actions
        if let Some(tab) = action.tab {
            self.tab = tab;
            if tab == Tab::Backup {
                self.refresh_backups();
            }
        }
        if action.toggle_theme {
            self.dark = !self.dark;
        }
        if action.dismiss_notice {
            self.notice = None;
        }
        if action.open_admin {
            let url = self.config.admin_url();
            if let Err(error) = platform::open_external(&url) {
                self.notify(format!("Failed to open {url}: {error}"), false);
            }
        }
        if action.build && !self.busy_build {
            self.busy_build = true;
            let root = PathBuf::from(self.config.project_root.trim());
            self.notify("Building server in the background…", true);
            self.spawn_worker("launcher-build", move || WorkerEvent::BuildDone {
                for_wizard: false,
                result: ops::build_server(&root),
            });
        }
        if action.start {
            match self.start_server_internal() {
                Ok(()) => self.notify("Server started", true),
                Err(error) => self.notify(error, false),
            }
        }
        if action.stop {
            match self.stop_server_internal() {
                Ok(()) => self.notify("Server stopped", true),
                Err(error) => self.notify(error, false),
            }
        }
        if action.restart {
            match self.restart_server_internal() {
                Ok(()) => self.notify("Server restarted", true),
                Err(error) => self.notify(error, false),
            }
        }
        if action.save_config {
            self.config.normalize();
            match self.config.save() {
                Ok(()) => self.notify("Configuration saved", true),
                Err(error) => self.notify(format!("Save failed: {error}"), false),
            }
            self.update_probe();
        }
        if action.write_env {
            match self.config.write_env_file() {
                Ok(path) => self.notify(format!("Environment written to {path}"), true),
                Err(error) => self.notify(format!("Write .env failed: {error}"), false),
            }
        }
        if action.reset_config {
            self.config = LauncherConfig::default();
            self.admin_display = self.config.admin_display_name.clone();
            self.notify("Configuration reset to defaults (not yet saved)", true);
            self.update_probe();
        }
        if action.open_backup_dir {
            let dir = PathBuf::from(self.config.backup_dir.trim());
            let _ = std::fs::create_dir_all(&dir);
            let _ = platform::open_external(&dir.to_string_lossy());
        }
        if action.open_log_dir {
            let dir = PathBuf::from(self.config.log_file.trim());
            let target = dir.parent().unwrap_or(std::path::Path::new("."));
            let _ = std::fs::create_dir_all(target);
            let _ = platform::open_external(&target.to_string_lossy());
        }
        if action.create_backup && !self.busy_backup {
            self.busy_backup = true;
            let cfg = self.config.clone();
            self.notify("Creating backup…", true);
            self.spawn_worker("launcher-backup", move || {
                WorkerEvent::BackupDone(ops::create_backup(&cfg))
            });
        }
        if action.restore_backup && !self.busy_restore {
            let path = PathBuf::from(self.selected_backup.trim());
            if path.is_dir() {
                if self.child.is_some() {
                    let _ = self.stop_server_internal();
                }
                self.busy_restore = true;
                self.confirm_restore = false;
                let cfg = self.config.clone();
                let restore_cfg = self.restore_config;
                self.notify("Restoring backup…", true);
                self.spawn_worker("launcher-restore", move || {
                    WorkerEvent::RestoreDone(ops::restore_backup(&path, &cfg, restore_cfg))
                });
            } else {
                self.notify("Select a backup folder first", false);
            }
        }
        if action.run_migration && !self.busy_migrate {
            self.busy_migrate = true;
            let cfg = self.config.clone();
            self.notify("Running database migration…", true);
            self.spawn_worker("launcher-migrate", move || {
                WorkerEvent::MigrateDone(ops::run_migration(&cfg))
            });
        }
        if action.start_wizard {
            self.start_wizard();
        }
        if action.open_wizard {
            self.tab = Tab::Wizard;
        }
        if action.admin_login && !self.busy_admin {
            let base = self.config.base_url();
            let user = self.config.admin_user_or_default().to_string();
            let pass = self.admin_password.clone();
            if pass.is_empty() {
                self.notify("Enter the administrator password first", false);
            } else {
                self.busy_admin = true;
                self.spawn_worker("launcher-admin-login", move || {
                    WorkerEvent::AdminLoginDone(ops::admin_login(&base, &user, &pass))
                });
            }
        }
        if action.admin_init && !self.busy_admin {
            let cfg = self.config.clone();
            let pass = self.admin_password.clone();
            let display = self.admin_display.clone();
            if pass.is_empty() {
                self.notify("Enter an administrator password first", false);
            } else {
                self.busy_admin = true;
                self.spawn_worker("launcher-admin-init", move || {
                    let base = cfg.base_url();
                    let user = cfg.admin_user_or_default().to_string();
                    let result = ops::bootstrap_admin(
                        &base,
                        &cfg.bootstrap_token,
                        &user,
                        if display.trim().is_empty() {
                            &user
                        } else {
                            display.trim()
                        },
                        &pass,
                    )
                    .map(|token| (format!("Administrator '{user}' initialized"), token));
                    WorkerEvent::AdminInitDone {
                        for_wizard: false,
                        result,
                    }
                });
            }
        }
        if action.admin_update && !self.busy_admin {
            if self.admin_token.is_empty() {
                self.notify("Sign in as administrator first", false);
            } else {
                let base = self.config.base_url();
                let token = self.admin_token.clone();
                let user = self.config.admin_user_or_default().to_string();
                let display = self.admin_display.clone();
                let new_pass = self.new_password.clone();
                self.busy_admin = true;
                self.spawn_worker("launcher-admin-update", move || {
                    WorkerEvent::AdminUpdateDone(ops::update_admin_account(
                        &base, &token, &user, &display, &new_pass,
                    ))
                });
            }
        }
        if action.admin_create && !self.busy_admin {
            if self.admin_token.is_empty() {
                self.notify("Sign in as administrator first", false);
            } else {
                let base = self.config.base_url();
                let token = self.admin_token.clone();
                let user = self.new_admin_user.clone();
                let display = self.new_admin_display.clone();
                let pass = self.new_admin_password.clone();
                self.busy_admin = true;
                self.spawn_worker("launcher-admin-create", move || {
                    WorkerEvent::AdminCreateDone(ops::create_admin_account(
                        &base, &token, &user, &display, &pass,
                    ))
                });
            }
        }
        if let Some((message, ok)) = action.toast {
            ui.toast(message).icon(if ok { IconName::Check } else { IconName::Info });
        }
        ui.request_repaint_after(Duration::from_millis(900));
    }
}

#[derive(Default)]
struct UiAction {
    tab: Option<Tab>,
    toggle_theme: bool,
    dismiss_notice: bool,
    build: bool,
    start: bool,
    stop: bool,
    restart: bool,
    open_admin: bool,
    save_config: bool,
    write_env: bool,
    reset_config: bool,
    open_backup_dir: bool,
    open_log_dir: bool,
    create_backup: bool,
    restore_backup: bool,
    run_migration: bool,
    start_wizard: bool,
    open_wizard: bool,
    admin_login: bool,
    admin_init: bool,
    admin_update: bool,
    admin_create: bool,
    toast: Option<(String, bool)>,
}

fn launcher_button(ui: &mut Ui<'_>, icon: IconName, label: &str, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .bg(p.rail_ink.alpha(0.08))
                .rounded(8.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon).size(13.0).text_color(p.rail_ink.alpha(0.75));
            ui.text(label)
                .text_size(10.0)
                .text_color(p.rail_ink.alpha(0.75));
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn section_title(ui: &mut Ui<'_>, title: &str, p: &Palette) {
    ui.text(title.to_uppercase())
        .text_size(10.0)
        .font_weight(FontWeight::BOLD)
        .letter_spacing(0.8)
        .text_color(p.muted);
}

fn field(ui: &mut Ui<'_>, label: &str, value: &mut String, password: bool, p: &Palette) {
    ui.column().w_fill().gap(4.0).children(|ui| {
        ui.text(label)
            .text_size(10.5)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.ink2);
        if password {
            ui.text_input(value)
                .w_fill()
                .placeholder(label)
                .small()
                .password();
        } else {
            ui.text_input(value).w_fill().placeholder(label).small();
        }
    });
}

fn text_area(ui: &mut Ui<'_>, label: &str, value: &mut String, rows: u32, p: &Palette) {
    ui.column().w_fill().gap(4.0).children(|ui| {
        ui.text(label)
            .text_size(10.5)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.ink2);
        ui.text_input(value)
            .w_fill()
            .placeholder(label)
            .small()
            .multiline(rows);
    });
}

fn toggle(ui: &mut Ui<'_>, label: &str, on: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(9.0),
        )
        .children_with_response(|ui| {
            ui.text(label)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink)
                .w_fill();
            ui.container(
                Style::row()
                    .w(36.0)
                    .h(20.0)
                    .p(2.0)
                    .items_center()
                    .bg(if on { p.accent } else { p.surface3 })
                    .rounded(99.0),
            )
            .children(|ui| {
                if on {
                    ui.container(Style::row().w_fill());
                }
                ui.container(
                    Style::row()
                        .size(16.0, 16.0)
                        .rounded(8.0)
                        .bg(p.on_accent),
                );
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn chip(ui: &mut Ui<'_>, label: &str, active: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28.0)
                .px(10.0)
                .items_center()
                .bg(if active { p.ink } else { p.paper })
                .border(1.0, if active { p.ink } else { p.line })
                .rounded(8.0),
        )
        .children_with_response(|ui| {
            ui.text(label)
                .text_size(11.0)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { p.surface } else { p.ink2 });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn stat_card(ui: &mut Ui<'_>, label: &str, value: &str, hint: &str, p: &Palette) {
    ui.column()
        .w_fill()
        .p(14.0)
        .gap(4.0)
        .bg(p.paper)
        .border(1.0, p.line)
        .rounded(13.0)
        .children(|ui| {
            ui.text(label.to_uppercase())
                .text_size(9.5)
                .font_weight(FontWeight::BOLD)
                .letter_spacing(0.6)
                .text_color(p.muted);
            ui.text(value)
                .text_size(22.0)
                .font_weight(FontWeight::BOLD)
                .text_color(p.ink);
            ui.text(hint).text_size(10.0).text_color(p.faint);
        });
}

fn dashboard_tab(
    ui: &mut Ui<'_>,
    p: &Palette,
    cfg: &mut LauncherConfig,
    child: Option<&Child>,
    started: Option<Instant>,
    status: &StatusSnapshot,
    action: &mut UiAction,
) {
    // Hero status card
    ui.container(
        Style::column()
            .w_fill()
            .p(18.0)
            .gap(12.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(16.0),
    )
    .children(|ui| {
        ui.row().w_fill().items_center().justify_between().gap(12.0).children(|ui| {
            ui.row().items_center().gap(12.0).children(|ui| {
                ui.container(
                    Style::row()
                        .size(46.0, 46.0)
                        .items_center()
                        .justify_center()
                        .bg(if status.online {
                            p.accent_soft
                        } else {
                            p.surface2
                        })
                        .rounded(14.0),
                )
                .children(|ui| {
                    ui.icon(if status.online {
                        IconName::Server
                    } else {
                        IconName::Cloud
                    })
                    .size(22.0)
                    .text_color(if status.online { p.accent_strong } else { p.muted });
                });
                ui.column().gap(3.0).children(|ui| {
                    ui.row().items_center().gap(8.0).children(|ui| {
                        ui.text(if status.online {
                            "RestSend Server is online"
                        } else if child.is_some() {
                            "RestSend Server is starting"
                        } else {
                            "RestSend Server is stopped"
                        })
                        .text_size(18.0)
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.ink);
                        let badge_bg = if status.online {
                            p.accent_soft
                        } else if child.is_some() {
                            p.amber_soft
                        } else {
                            p.surface2
                        };
                        let badge_ink = if status.online {
                            p.accent_strong
                        } else if child.is_some() {
                            p.amber
                        } else {
                            p.muted
                        };
                        ui.container(
                            Style::row().h(22.0).px(8.0).items_center().bg(badge_bg).rounded(99.0),
                        )
                        .children(|ui| {
                            ui.text(if status.online {
                                "ONLINE"
                            } else if child.is_some() {
                                "STARTING"
                            } else {
                                "OFFLINE"
                            })
                            .text_size(9.0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(badge_ink);
                        });
                    });
                    let pid = child.map(|c| c.id()).unwrap_or(0);
                    let uptime = started
                        .map(|t| format_duration(t.elapsed()))
                        .unwrap_or_else(|| "—".into());
                    ui.text(format!(
                        "{}  ·  PID {}  ·  uptime {}  ·  health {} ms{}",
                        cfg.base_url(),
                        if pid > 0 { pid.to_string() } else { "—".into() },
                        uptime,
                        status.latency_ms,
                        status
                            .checked_at
                            .as_ref()
                            .map(|t| format!("  ·  checked {t}"))
                            .unwrap_or_default()
                    ))
                    .text_size(11.0)
                    .text_color(p.muted);
                });
            });
            ui.row().items_center().gap(7.0).children(|ui| {
                if ui.button("Open Admin URL").outline().small().icon(IconName::ExternalLink).clicked() {
                    action.open_admin = true;
                }
                if child.is_none() {
                    if ui.button("Start Server").primary().small().icon(IconName::Play).clicked() {
                        action.start = true;
                    }
                } else if ui.button("Restart").outline().small().icon(IconName::Refresh).clicked() {
                    action.restart = true;
                }
                if child.is_some() && ui.button("Stop").danger().small().icon(IconName::Stop).clicked() {
                    action.stop = true;
                }
            });
        });
        if let Some(error) = &status.error {
            ui.container(
                Style::row()
                    .w_fill()
                    .px(10.0)
                    .py(6.0)
                    .gap(7.0)
                    .items_center()
                    .bg(p.danger.alpha(0.10))
                    .rounded(9.0),
            )
            .children(|ui| {
                ui.icon(IconName::Alert).size(13.0).text_color(p.danger);
                ui.text(error).text_size(10.5).text_color(p.danger);
            });
        }
    });

    // Stat grid
    let perf = status.perf.as_ref();
    let cards = [
        (
            "Health latency",
            format!("{} ms", status.latency_ms),
            "GET /api/health".to_string(),
        ),
        (
            "Active connections",
            perf.map(|v| v.active_connections.to_string()).unwrap_or_else(|| "—".into()),
            "WebSocket sessions".to_string(),
        ),
        (
            "Online users",
            perf.map(|v| v.online_users.to_string()).unwrap_or_else(|| "—".into()),
            "Presence sessions".to_string(),
        ),
        (
            "Total users",
            perf.map(|v| v.total_users.to_string()).unwrap_or_else(|| "—".into()),
            "Registered accounts".to_string(),
        ),
        (
            "Topics",
            perf.map(|v| v.total_topics.to_string()).unwrap_or_else(|| "—".into()),
            "Groups and direct chats".to_string(),
        ),
        (
            "Messages",
            perf.map(|v| v.total_messages.to_string()).unwrap_or_else(|| "—".into()),
            "Stored chat logs".to_string(),
        ),
        (
            "Telemetry reports",
            status
                .telemetry_total
                .map(|v| v.to_string())
                .unwrap_or_else(|| "—".into()),
            "Built-in collector".to_string(),
        ),
        (
            "Superusers",
            if status.online {
                status.superuser_count.to_string()
            } else {
                "—".into()
            },
            if status.bootstrap_initialized {
                "Admin initialized"
            } else {
                "Bootstrap pending"
            }
            .to_string(),
        ),
    ];
    for chunk in cards.chunks(4) {
        ui.row().w_fill().gap(10.0).children(|ui| {
            for (label, value, hint) in chunk {
                stat_card(ui, label, value, hint, p);
            }
        });
    }

    // Quick actions + deployment summary
    ui.row().w_fill().gap(14.0).items_start().children(|ui| {
        ui.container(
            Style::column()
                .w(320.0)
                .p(16.0)
                .gap(10.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Quick actions", p);
            let running = child.is_some();
            if ui
                .button("One-click deployment wizard")
                .primary()
                .small()
                .icon(IconName::Rocket)
                .w_fill()
                .clicked()
            {
                action.open_wizard = true;
            }
            if ui
                .button("Build server (release)")
                .outline()
                .small()
                .icon(IconName::Wrench)
                .w_fill()
                .clicked()
            {
                action.build = true;
            }
            ui.row().w_fill().gap(6.0).children(|ui| {
                if ui
                    .button("Backup now")
                    .outline()
                    .small()
                    .icon(IconName::Archive)
                    .clicked()
                {
                    action.create_backup = true;
                }
                if ui
                    .button("Migrate DB")
                    .outline()
                    .small()
                    .icon(IconName::Database)
                    .clicked()
                {
                    action.run_migration = true;
                }
                if running && ui.button("Restart").outline().small().clicked() {
                    action.restart = true;
                }
            });
            if ui
                .button("Open admin URL")
                .outline()
                .small()
                .icon(IconName::ExternalLink)
                .w_fill()
                .clicked()
            {
                action.open_admin = true;
            }
        });
        ui.container(
            Style::column()
                .w_fill()
                .p(16.0)
                .gap(8.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Deployment", p);
            let binary = cfg.resolve_server_binary();
            let rows = [
                ("Project root", cfg.project_root.clone()),
                (
                    "Server binary",
                    binary
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| format!("NOT FOUND — expected {}", cfg.expected_server_binary().display())),
                ),
                ("Working directory", cfg.working_directory().to_string_lossy().to_string()),
                ("Database", cfg.database_url.clone()),
                ("Data directory", cfg.data_dir.clone()),
                ("Log file", cfg.log_file.clone()),
                ("Admin URL", cfg.admin_url()),
            ];
            for (label, value) in rows {
                ui.row().w_fill().items_start().gap(10.0).children(|ui| {
                    ui.text(label)
                        .text_size(10.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .w(112.0);
                    ui.text(value)
                        .text_size(11.0)
                        .text_color(p.ink2)
                        .w_fill()
                        .selectable();
                });
            }
        });
    });
}

fn server_tab(ui: &mut Ui<'_>, p: &Palette, cfg: &mut LauncherConfig, action: &mut UiAction) {
    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(12.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Paths & process", p);
        let mut path_field = |ui: &mut Ui<'_>, label: &str, value: &mut String, dialog: &str, folder: bool| {
            ui.row().w_fill().items_end().gap(8.0).children(|ui| {
                ui.column().w_fill().children(|ui| field(ui, label, value, false, p));
                if ui.button("Browse").outline().small().icon(if folder { IconName::FolderOpen } else { IconName::FileSearch }).clicked() {
                    let dialog_builder = if folder {
                        FileDialog::open_folder()
                    } else {
                        FileDialog::open_file()
                    };
                    let current = PathBuf::from(value.trim());
                    let directory = if current.is_dir() {
                        current
                    } else {
                        current.parent().map(|p| p.to_path_buf()).unwrap_or_default()
                    };
                    ui.show_file_dialog(dialog, dialog_builder.title(label).directory(directory));
                }
            });
        };
        path_field(ui, "Project root (Cargo workspace)", &mut cfg.project_root, "launcher-project", true);
        path_field(ui, "Server binary (empty = auto-detect)", &mut cfg.server_binary, "launcher-binary", false);
        path_field(ui, "Working directory (empty = auto-detect)", &mut cfg.working_dir, "launcher-workdir", true);
        path_field(ui, "Data directory", &mut cfg.data_dir, "launcher-data", true);
        ui.row().w_fill().gap(12.0).children(|ui| {
            ui.column().w_fill().children(|ui| field(ui, "Log file", &mut cfg.log_file, false, p));
            ui.column().w_fill().children(|ui| field(ui, "Managed .env export path", &mut cfg.env_file, false, p));
            ui.column().w_fill().children(|ui| field(ui, "Backup directory", &mut cfg.backup_dir, false, p));
        });
    });

    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(12.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Network & API", p);
        ui.row().w_fill().gap(12.0).children(|ui| {
            ui.column().w(180.0).children(|ui| field(ui, "Listen host", &mut cfg.host, false, p));
            let mut port = cfg.port.to_string();
            ui.column().w(110.0).children(|ui| {
                field(ui, "Port", &mut port, false, p);
            });
            if let Ok(value) = port.parse::<u16>() {
                cfg.port = value;
            }
            ui.column().w(130.0).children(|ui| field(ui, "API prefix", &mut cfg.api_prefix, false, p));
            ui.column().w(140.0).children(|ui| field(ui, "OpenAPI prefix", &mut cfg.openapi_prefix, false, p));
            ui.column().w_fill().children(|ui| {
                field(ui, "JWT user id field", &mut cfg.jwt_userid_field, false, p)
            });
        });
        ui.row().w_fill().gap(12.0).items_end().children(|ui| {
            ui.column().w_fill().children(|ui| field(ui, "OPENAPI_TOKEN", &mut cfg.openapi_token, true, p));
            if ui.button("Generate").outline().small().clicked() {
                cfg.openapi_token = generate_token("rs_openapi");
            }
            ui.column().w_fill().children(|ui| field(ui, "BOOTSTRAP_TOKEN", &mut cfg.bootstrap_token, true, p));
            if ui.button("Generate").outline().small().clicked() {
                cfg.bootstrap_token = generate_token("rs_bootstrap");
            }
        });
        ui.row().w_fill().gap(12.0).items_end().children(|ui| {
            ui.column().w_fill().children(|ui| field(ui, "JWT_SECRET (optional external OAuth/OIDC)", &mut cfg.jwt_secret, true, p));
            if ui.button("Generate").outline().small().clicked() {
                cfg.jwt_secret = generate_token("rs_jwt");
            }
            ui.column().w_fill().children(|ui| {
                ui.row().items_center().gap(8.0).children(|ui| {
                    if ui.button("Use SQLite in data dir").outline().small().icon(IconName::Database).clicked() {
                        cfg.database_url = format!(
                            "sqlite://{}?mode=rwc",
                            PathBuf::from(cfg.data_dir.trim())
                                .join("restsend-server.db")
                                .to_string_lossy()
                        );
                    }
                    if ui.button("Use SQLite :memory:").ghost().small().clicked() {
                        cfg.database_url = "sqlite::memory:".into();
                    }
                });
            });
        });
        field(ui, "DATABASE_URL (SQLite/MySQL)", &mut cfg.database_url, false, p);
    });

    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(12.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Security, limits & integrations", p);
        ui.row().w_fill().gap(12.0).children(|ui| {
            ui.column().w_fill().children(|ui| {
                section_title(ui, "Presence backend", p);
                ui.row().gap(6.0).children(|ui| {
                    if chip(ui, "memory", cfg.presence_backend == "memory", p) {
                        cfg.presence_backend = "memory".into();
                    }
                    if chip(ui, "db", cfg.presence_backend == "db", p) {
                        cfg.presence_backend = "db".into();
                    }
                });
            });
            ui.column().w(170.0).children(|ui| field(ui, "MAX_UPLOAD_BYTES", &mut cfg.max_upload_bytes, false, p));
            ui.column().w_fill().children(|ui| field(ui, "OUTBOUND_ALLOWED_HOSTS", &mut cfg.outbound_allowed_hosts, false, p));
            ui.column().w_fill().children(|ui| field(ui, "CORS_ALLOWED_ORIGINS", &mut cfg.cors_allowed_origins, false, p));
        });
        ui.row().w_fill().gap(10.0).children(|ui| {
            ui.column().w_fill().children(|ui| {
                if toggle(ui, "COOKIE_SECURE", cfg.cookie_secure, p) {
                    cfg.cookie_secure = !cfg.cookie_secure;
                }
            });
            ui.column().w_fill().children(|ui| {
                if toggle(ui, "TRUST_PROXY_HEADERS", cfg.trust_proxy_headers, p) {
                    cfg.trust_proxy_headers = !cfg.trust_proxy_headers;
                }
            });
            ui.column().w_fill().children(|ui| {
                if toggle(ui, "OUTBOUND_ALLOW_PRIVATE", cfg.outbound_allow_private, p) {
                    cfg.outbound_allow_private = !cfg.outbound_allow_private;
                }
            });
        });
        text_area(ui, "WEBHOOKS (global outbound targets, one URL per line)", &mut cfg.webhook_targets, 3, p);
        text_area(ui, "BOT_WEBHOOKS (group bot registrations JSON)", &mut cfg.bot_webhooks, 3, p);
    });

    ui.row().w_fill().gap(8.0).children(|ui| {
        if ui.button("Save configuration").primary().small().icon(IconName::Check).clicked() {
            action.save_config = true;
        }
        if ui.button("Write .env").outline().small().icon(IconName::FileConfig).clicked() {
            action.write_env = true;
        }
        if ui.button("Reset defaults").ghost().small().icon(IconName::Refresh).clicked() {
            action.reset_config = true;
        }
    });
}

fn wizard_step_row(ui: &mut Ui<'_>, index: usize, title: &str, state: &str, p: &Palette) {
    let (bg, fg, icon) = match state {
        "done" => (p.accent_soft, p.accent_strong, IconName::Check),
        "active" => (p.amber_soft, p.amber, IconName::Clock),
        "failed" => (p.danger.alpha(0.12), p.danger, IconName::Alert),
        _ => (p.surface2, p.muted, IconName::Clock),
    };
    ui.container(
        Style::row()
            .w_fill()
            .p(10.0)
            .gap(10.0)
            .items_center()
            .bg(if state == "idle" { p.surface2 } else { bg })
            .border(1.0, p.line)
            .rounded(11.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .size(26.0, 26.0)
                .items_center()
                .justify_center()
                .bg(p.paper)
                .rounded(13.0),
        )
        .children(|ui| {
            ui.icon(icon).size(13.0).text_color(fg);
        });
        ui.column().w_fill().gap(1.0).children(|ui| {
            ui.text(format!("{index}. {title}"))
                .text_size(12.0)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink);
            ui.text(match state {
                "done" => "Completed",
                "active" => "In progress",
                "failed" => "Failed",
                _ => "Pending",
            })
            .text_size(10.0)
            .text_color(p.muted);
        });
    });
}

fn wizard_tab(
    ui: &mut Ui<'_>,
    p: &Palette,
    cfg: &mut LauncherConfig,
    admin_password: &mut String,
    admin_display: &mut String,
    stage: &WizardStage,
    wizard_log: &mut Vec<String>,
    status: &StatusSnapshot,
    child: Option<&Child>,
    busy_build: bool,
    busy_admin: bool,
    action: &mut UiAction,
) {
    let (title, color) = match stage {
        WizardStage::Idle => ("Ready for one-click deployment", p.ink),
        WizardStage::Building => ("Building server…", p.amber),
        WizardStage::Starting => ("Starting server…", p.amber),
        WizardStage::WaitingHealth { .. } => ("Waiting for health check…", p.amber),
        WizardStage::InitializingAdmin => ("Initializing administrator…", p.amber),
        WizardStage::Done => ("Deployment completed", p.accent_strong),
        WizardStage::Failed(_) => ("Deployment failed", p.danger),
    };
    ui.container(
        Style::column()
            .w_fill()
            .p(18.0)
            .gap(12.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(16.0),
    )
    .children(|ui| {
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.column().gap(3.0).children(|ui| {
                ui.text(title)
                    .text_size(18.0)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color);
                ui.text(format!(
                    "{}  ·  data {}  ·  database {}",
                    cfg.base_url(),
                    cfg.data_dir,
                    cfg.database_url
                ))
                .text_size(11.0)
                .text_color(p.muted);
            });
            ui.button(if matches!(stage, WizardStage::Building | WizardStage::Starting | WizardStage::WaitingHealth { .. } | WizardStage::InitializingAdmin) {
                "Running…"
            } else if matches!(stage, WizardStage::Idle) {
                "Run one-click deployment"
            } else {
                "Run again"
            })
            .primary()
            .small()
            .icon(IconName::Rocket)
            .loading(busy_build || busy_admin || matches!(stage, WizardStage::WaitingHealth { .. }))
            .disabled(matches!(stage, WizardStage::Building | WizardStage::Starting | WizardStage::WaitingHealth { .. } | WizardStage::InitializingAdmin))
            .clicked()
            .then(|| action.start_wizard = true);
        });
        ui.row().w_fill().gap(12.0).children(|ui| {
            ui.column().w_fill().children(|ui| {
                if toggle(ui, "Build server release binary before deploy", cfg.build_before_deploy, p) {
                    cfg.build_before_deploy = !cfg.build_before_deploy;
                }
            });
            ui.column().w_fill().children(|ui| {
                if toggle(ui, "Include uploaded attachments in backups", cfg.include_uploads_in_backup, p) {
                    cfg.include_uploads_in_backup = !cfg.include_uploads_in_backup;
                }
            });
        });
        ui.row().w_fill().gap(8.0).children(|ui| {
            ui.column().w_fill().children(|ui| {
                field(ui, "Administrator user ID", &mut cfg.admin_user, false, p)
            });
            ui.column().w_fill().children(|ui| field(ui, "Display name", admin_display, false, p));
            ui.column().w_fill().children(|ui| field(ui, "Administrator password (first init / sign in)", admin_password, true, p));
        });
        ui.row().items_center().gap(8.0).children(|ui| {
            if matches!(stage, WizardStage::Done) {
                ui.icon(IconName::Check).size(15.0).text_color(p.accent_strong);
                ui.text(format!("Server online · admin URL {}", cfg.admin_url()))
                    .text_size(11.5)
                    .text_color(p.accent_strong);
                if ui.button("Open Admin URL").outline().small().icon(IconName::ExternalLink).clicked() {
                    action.open_admin = true;
                }
            } else if let WizardStage::Failed(error) = stage {
                ui.icon(IconName::Alert).size(15.0).text_color(p.danger);
                ui.text(error).text_size(11.5).text_color(p.danger);
            } else {
                ui.text(format!(
                    "Health: {} · superusers: {} · admin initialized: {}",
                    if status.online { "online" } else { "offline" },
                    status.superuser_count,
                    status.bootstrap_initialized
                ))
                .text_size(11.0)
                .text_color(p.muted);
            }
        });
    });

    ui.row().w_fill().gap(14.0).items_start().children(|ui| {
        ui.container(
            Style::column()
                .w(360.0)
                .p(16.0)
                .gap(8.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Deployment steps", p);
            let stage_idx = match stage {
                WizardStage::Idle => 0,
                WizardStage::Building => 1,
                WizardStage::Starting => 2,
                WizardStage::WaitingHealth { .. } => 3,
                WizardStage::InitializingAdmin => 4,
                WizardStage::Done => 5,
                WizardStage::Failed(_) => 5,
            };
            let state_for = |idx: usize| -> &'static str {
                if matches!(stage, WizardStage::Done) {
                    return "done";
                }
                if let WizardStage::Failed(_) = stage {
                    return if idx <= stage_idx { "failed" } else { "idle" };
                }
                if idx < stage_idx {
                    "done"
                } else if idx == stage_idx {
                    "active"
                } else {
                    "idle"
                }
            };
            wizard_step_row(ui, 1, "Build server binary (optional)", if cfg.build_before_deploy || cfg.resolve_server_binary().is_none() { state_for(1) } else { "done" }, p);
            wizard_step_row(ui, 2, "Save config, create directories", state_for(2), p);
            wizard_step_row(ui, 3, "Start server process", state_for(3), p);
            wizard_step_row(ui, 4, "Wait for health check", state_for(4), p);
            wizard_step_row(ui, 5, "Initialize / sign in administrator", state_for(5), p);
            ui.text(format!(
                "Server process: {} · status: {}",
                child.map(|c| format!("pid {}", c.id())).unwrap_or_else(|| "stopped".into()),
                if status.online { "online" } else { "offline" }
            ))
            .text_size(10.5)
            .text_color(p.muted);
        });
        ui.container(
            Style::column()
                .w_fill()
                .p(16.0)
                .gap(8.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Deployment log", p);
            ui.container(
                Style::column()
                    .w_fill()
                    .max_h(300.0)
                    .p(10.0)
                    .gap(3.0)
                    .bg(p.surface2)
                    .border(1.0, p.line)
                    .rounded(10.0),
            )
            .children(|ui| {
                ui.scroll().w_fill().h(260.0).children(|ui| {
                    ui.column().w_fill().gap(2.0).children(|ui| {
                        if wizard_log.is_empty() {
                            ui.text("No deployment run yet. Configure the server, enter an admin password and click Run one-click deployment.")
                                .text_size(11.0)
                                .text_color(p.muted);
                        }
                        for line in wizard_log.iter() {
                            ui.text(line).text_size(10.5).mono().text_color(p.ink2).selectable();
                        }
                    });
                });
            });
        });
    });
}

fn backup_tab(
    ui: &mut Ui<'_>,
    p: &Palette,
    cfg: &mut LauncherConfig,
    backups: &[BackupInfo],
    selected_backup: &mut String,
    restore_config: &mut bool,
    confirm_restore: &mut bool,
    log_text: &mut String,
    migration_output: &str,
    busy_backup: bool,
    busy_restore: bool,
    busy_migrate: bool,
    action: &mut UiAction,
) {
    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(10.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Data backup", p);
        ui.row().w_fill().gap(8.0).items_end().children(|ui| {
            ui.column().w_fill().children(|ui| field(ui, "Backup directory", &mut cfg.backup_dir, false, p));
            if ui.button("Browse").outline().small().icon(IconName::FolderOpen).clicked() {
                let current = PathBuf::from(cfg.backup_dir.trim());
                ui.show_file_dialog("launcher-backup-dir", FileDialog::open_folder().title("Backup directory").directory(current));
            }
            if ui.button("Open folder").outline().small().icon(IconName::Folder).clicked() {
                action.open_backup_dir = true;
            }
        });
        if toggle(ui, "Include uploaded attachments from temp/restsend-backend-uploads", cfg.include_uploads_in_backup, p) {
            cfg.include_uploads_in_backup = !cfg.include_uploads_in_backup;
        }
        ui.row().items_center().gap(8.0).children(|ui| {
            if ui
                .button("Create backup")
                .primary()
                .small()
                .icon(IconName::Archive)
                .loading(busy_backup)
                .disabled(busy_backup)
                .clicked()
            {
                action.create_backup = true;
            }
            ui.text("Backs up launcher.json, SQLite DB (if configured), and optional attachments with SHA-256 manifest.")
                .text_size(10.5)
                .text_color(p.muted);
        });
        if backups.is_empty() {
            ui.text("No backups found in the backup directory.")
                .text_size(11.0)
                .text_color(p.muted);
        } else {
            ui.container(
                Style::column()
                    .w_fill()
                    .p(10.0)
                    .gap(5.0)
                    .bg(p.surface2)
                    .border(1.0, p.line)
                    .rounded(10.0),
            )
            .children(|ui| {
                for backup in backups {
                    let active = selected_backup.trim() == backup.path;
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .p(8.0)
                                .gap(8.0)
                                .items_center()
                                .bg(if active { p.accent_soft } else { p.paper })
                                .border(1.0, if active { p.accent } else { p.line })
                                .rounded(8.0),
                        )
                        .children_with_response(|ui| {
                            ui.icon(IconName::Archive)
                                .size(14.0)
                                .text_color(if active { p.accent_strong } else { p.muted });
                            ui.column().w_fill().gap(1.0).children(|ui| {
                                ui.text(Path::new(&backup.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| backup.path.clone()))
                                    .text_size(11.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                ui.text(format!(
                                    "{} · {} files · {}{}{}",
                                    backup.created_at,
                                    backup.files,
                                    format_bytes(backup.total_bytes),
                                    if backup.sqlite_included { " · SQLite" } else { "" },
                                    if backup.uploads_included { " · uploads" } else { "" }
                                ))
                                .text_size(10.0)
                                .text_color(p.muted);
                            });
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        *selected_backup = backup.path.clone();
                        *confirm_restore = false;
                    }
                }
            });
        }
    });

    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(10.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Restore & migrate", p);
        ui.row().w_fill().gap(8.0).items_end().children(|ui| {
            ui.column().w_fill().children(|ui| field(ui, "Selected backup folder", selected_backup, false, p));
            if ui.button("Choose folder").outline().small().icon(IconName::FolderOpen).clicked() {
                let current = PathBuf::from(selected_backup.trim());
                let dir = if current.is_dir() { current } else { PathBuf::from(cfg.backup_dir.trim()) };
                ui.show_file_dialog("launcher-backup-pick", FileDialog::open_folder().title("Choose backup folder").directory(dir));
            }
        });
        if toggle(ui, "Also restore launcher configuration from backup", *restore_config, p) {
            *restore_config = !*restore_config;
        }
        if *confirm_restore {
            ui.container(
                Style::row()
                    .w_fill()
                    .p(10.0)
                    .gap(8.0)
                    .items_center()
                    .bg(p.danger.alpha(0.10))
                    .border(1.0, p.danger.alpha(0.35))
                    .rounded(10.0),
            )
            .children(|ui| {
                ui.icon(IconName::Alert).size(14.0).text_color(p.danger);
                ui.text("Restoring will stop the server and replace the configured database (a pre-restore copy is kept). Continue?")
                    .text_size(11.0)
                    .text_color(p.ink)
                    .w_fill();
                if ui.button("Confirm restore").danger().small().loading(busy_restore).disabled(busy_restore).clicked() {
                    action.restore_backup = true;
                }
                if ui.button("Cancel").ghost().small().clicked() {
                    *confirm_restore = false;
                }
            });
        } else if ui
            .button("Restore selected backup")
            .outline()
            .small()
            .icon(IconName::History)
            .disabled(selected_backup.trim().is_empty() || busy_restore)
            .clicked()
        {
            *confirm_restore = true;
        }
        ui.container(Style::row().w_fill().h(1.0).bg(p.line));
        ui.row().items_center().gap(8.0).children(|ui| {
            if ui
                .button("Run database migration (MIGRATE_ONLY)")
                .outline()
                .small()
                .icon(IconName::Database)
                .loading(busy_migrate)
                .disabled(busy_migrate)
                .clicked()
            {
                action.run_migration = true;
            }
            ui.text("Starts the configured server binary with RUN_MIGRATIONS=true and MIGRATE_ONLY=true, then exits.")
                .text_size(10.5)
                .text_color(p.muted);
        });
        if !migration_output.trim().is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .max_h(140.0)
                    .p(8.0)
                    .bg(p.surface2)
                    .border(1.0, p.line)
                    .rounded(8.0),
            )
            .children(|ui| {
                ui.text(migration_output)
                    .text_size(10.0)
                    .mono()
                    .text_color(p.ink2)
                    .selectable();
            });
        }
        let _ = log_text;
    });
}

fn admin_tab(
    ui: &mut Ui<'_>,
    p: &Palette,
    cfg: &mut LauncherConfig,
    status: &StatusSnapshot,
    admin_password: &mut String,
    admin_display: &mut String,
    token_present: &mut bool,
    new_admin_user: &mut String,
    new_admin_display: &mut String,
    new_admin_password: &mut String,
    new_password: &mut String,
    busy_admin: bool,
    action: &mut UiAction,
) {
    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(10.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        section_title(ui, "Admin console & sign in", p);
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.column().gap(3.0).children(|ui| {
                ui.text(format!("Admin URL: {}", cfg.admin_url()))
                    .text_size(12.0)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink);
                ui.text(format!(
                    "Server: {} · initialized: {} · superusers: {}",
                    if status.online { "online" } else { "offline" },
                    status.bootstrap_initialized,
                    status.superuser_count
                ))
                .text_size(10.5)
                .text_color(p.muted);
            });
            ui.row().items_center().gap(8.0).children(|ui| {
                if *token_present {
                    ui.container(
                        Style::row().h(22.0).px(8.0).items_center().bg(p.accent_soft).rounded(99.0),
                    )
                    .children(|ui| {
                        ui.text("ADMIN SIGNED IN")
                            .text_size(9.0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent_strong);
                    });
                }
                if ui.button("Open Admin URL").primary().small().icon(IconName::ExternalLink).clicked() {
                    action.open_admin = true;
                }
            });
        });
        ui.row().w_fill().gap(10.0).children(|ui| {
            ui.column().w_fill().children(|ui| {
                field(ui, "Administrator user ID", &mut cfg.admin_user, false, p)
            });
            ui.column().w_fill().children(|ui| field(ui, "Display name", admin_display, false, p));
            ui.column().w_fill().children(|ui| field(ui, "Password", admin_password, true, p));
        });
        ui.row().items_center().gap(8.0).children(|ui| {
            if ui
                .button("Sign in as admin")
                .outline()
                .small()
                .icon(IconName::Key)
                .loading(busy_admin)
                .disabled(busy_admin)
                .clicked()
            {
                action.admin_login = true;
            }
            if ui
                .button("Initialize first admin")
                .primary()
                .small()
                .icon(IconName::Shield)
                .disabled(busy_admin || (status.bootstrap_initialized && status.superuser_count > 0))
                .clicked()
            {
                action.admin_init = true;
            }
            ui.text(if !status.online {
                "Start the server before managing the administrator account."
            } else if status.bootstrap_initialized && status.superuser_count > 0 {
                "An administrator exists. Sign in to manage accounts."
            } else {
                "No superuser exists yet. Bootstrap creates the first administrator."
            })
            .text_size(10.5)
            .text_color(p.muted);
        });
    });

    ui.row().w_fill().gap(14.0).items_start().children(|ui| {
        ui.container(
            Style::column()
                .w_fill()
                .p(16.0)
                .gap(10.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Update current admin", p);
            field(ui, "New password (leave blank to keep)", new_password, true, p);
            if ui
                .button("Update display name / password")
                .outline()
                .small()
                .icon(IconName::Check)
                .disabled(busy_admin || !*token_present)
                .clicked()
            {
                action.admin_update = true;
            }
            ui.text("Requires admin sign-in above. Password changes take effect immediately.")
                .text_size(10.5)
                .text_color(p.muted);
        });
        ui.container(
            Style::column()
                .w_fill()
                .p(16.0)
                .gap(10.0)
                .bg(p.paper)
                .border(1.0, p.line)
                .rounded(15.0),
        )
        .children(|ui| {
            section_title(ui, "Create another administrator", p);
            field(ui, "New admin user ID", new_admin_user, false, p);
            field(ui, "Display name", new_admin_display, false, p);
            field(ui, "Password", new_admin_password, true, p);
            if ui
                .button("Create administrator")
                .outline()
                .small()
                .icon(IconName::UserPlus)
                .disabled(busy_admin || !*token_present)
                .clicked()
            {
                action.admin_create = true;
            }
            ui.text("Registers a new account and grants superuser (staff) access.")
                .text_size(10.5)
                .text_color(p.muted);
        });
    });
}

fn logs_tab(
    ui: &mut Ui<'_>,
    p: &Palette,
    cfg: &LauncherConfig,
    log_text: &str,
    activity: &mut Vec<String>,
    action: &mut UiAction,
) {
    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(10.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.column().gap(2.0).children(|ui| {
                section_title(ui, "Server log", p);
                ui.text(cfg.log_file.clone()).text_size(10.5).text_color(p.muted).truncate();
            });
            ui.row().items_center().gap(7.0).children(|ui| {
                if ui.button("Open log folder").outline().small().icon(IconName::FolderOpen).clicked() {
                    action.open_log_dir = true;
                }
            });
        });
        ui.container(
            Style::column()
                .w_fill()
                .max_h(360.0)
                .p(12.0)
                .bg(p.surface2)
                .border(1.0, p.line)
                .rounded(11.0),
        )
        .children(|ui| {
            ui.scroll().w_fill().h(320.0).children(|ui| {
                ui.column().w_fill().gap(2.0).children(|ui| {
                    if log_text.trim().is_empty() {
                        ui.text("No log content yet. Start the server to see output here.")
                            .text_size(11.0)
                            .text_color(p.muted);
                    } else {
                        let tail: Vec<&str> = log_text.lines().rev().take(160).collect();
                        for line in tail.into_iter().rev() {
                            ui.text(line).text_size(10.5).mono().text_color(p.ink2).selectable();
                        }
                    }
                });
            });
        });
    });
    ui.container(
        Style::column()
            .w_fill()
            .p(16.0)
            .gap(10.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(15.0),
    )
    .children(|ui| {
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            section_title(ui, "Launcher activity", p);
            if ui.button("Clear").ghost().small().clicked() {
                activity.clear();
            }
        });
        ui.container(
            Style::column()
                .w_fill()
                .max_h(220.0)
                .p(12.0)
                .bg(p.surface2)
                .border(1.0, p.line)
                .rounded(11.0),
        )
        .children(|ui| {
            ui.scroll().w_fill().h(180.0).children(|ui| {
                ui.column().w_fill().gap(2.0).children(|ui| {
                    if activity.is_empty() {
                        ui.text("No launcher activity yet.").text_size(11.0).text_color(p.muted);
                    } else {
                        for line in activity.iter().rev().take(120) {
                            ui.text(line).text_size(10.5).mono().text_color(p.ink2).selectable();
                        }
                    }
                });
            });
        });
    });
}

fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn window_options() -> Options {
    let icon = Bitmap::from_png(include_bytes!("../../../desktop/assets/icon.png"))
        .expect("bundled icon PNG");
    Options::new("RestSend Launcher")
        .size(1280, 860)
        .min_size(1080, 720)
        .icon(icon)
}
