pub mod agent;
mod crypto;
mod credential_file;
pub mod database;
pub mod db;
mod ffi;
pub mod host_key;
pub mod models;
mod monitor;
pub mod plugins;
pub mod redact;
pub mod server_organization;
mod sftp;
mod sftp_transfer;
mod ssh;
pub mod ssh_import;
pub mod sync;
pub mod tunnel;
mod service;
pub mod desktop;
mod desktop_config;
mod transport;

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

pub struct OrbitApp {
    pub db: db::Database,
    pub transfers: sftp_transfer::TransferRegistry,
    pub db_path: String,
    pub ssh: Mutex<ssh::SshManager>,
    pub pool: transport::SessionPool,
    pub agent_jobs: Mutex<agent::AgentJobRegistry>,
    pub tunnels: tunnel::TunnelRegistry,
    pub plugins: plugins::PluginHost,
    pub agent_redact_secrets: AtomicBool,
    pub last_error: Mutex<Option<String>>,
}

impl OrbitApp {
    pub fn new(db_path: &str) -> anyhow::Result<Self> {
        let database = db::Database::new(db_path)?;
        Ok(Self {
            db: database,
            transfers: sftp_transfer::TransferRegistry::default(),
            db_path: db_path.to_string(),
            ssh: Mutex::new(ssh::SshManager::new()),
            pool: transport::SessionPool::new(),
            agent_jobs: Mutex::new(agent::AgentJobRegistry::new()),
            tunnels: tunnel::TunnelRegistry::new(),
            plugins: plugins::PluginHost::for_db_path(db_path),
            agent_redact_secrets: AtomicBool::new(true),
            last_error: Mutex::new(None),
        })
    }

    pub fn clear_error(&self) {
        if let Ok(mut last_error) = self.last_error.lock() {
            *last_error = None;
        }
    }

    pub fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut last_error) = self.last_error.lock() {
            *last_error = Some(message.into());
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|e| e.clone())
    }
}

fn cleanup_old_logs(app_dir: &std::path::Path, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(app_dir) else { return };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("orbit.log.") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else { continue };
        if now.duration_since(modified).unwrap_or_default() > max_age {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) fn background_command<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub(crate) fn init_logging(app_dir: &str) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::Layer;

    if app_dir.trim().is_empty() {
        return;
    }

    static LOG_INIT: std::sync::Once = std::sync::Once::new();
    let app_dir_owned = app_dir.to_string();
    LOG_INIT.call_once(|| {
        let log_dir = std::path::Path::new(&app_dir_owned);
        cleanup_old_logs(log_dir, std::time::Duration::from_secs(7 * 24 * 3600));

        let file_appender = tracing_appender::rolling::daily(log_dir, "orbit.log");
        let (file_writer, _guard) = tracing_appender::non_blocking(file_appender);

        let file_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::try_new("orbit_core=info,orbit_windows=info,orbit=info")
                .unwrap_or_else(|_| EnvFilter::new("info"))
        });

        let file_layer = tracing_subscriber::fmt::layer()
            .with_writer(file_writer)
            .with_ansi(false)
            .with_target(true)
            .with_filter(file_filter);

        let console_layer = tracing_subscriber::fmt::layer()
            .with_ansi(true)
            .with_target(false)
            .with_filter(
                EnvFilter::try_new("orbit_core=info,orbit_windows=info,orbit=info")
                    .unwrap_or_else(|_| EnvFilter::new("info")),
            );

        let subscriber = tracing_subscriber::registry()
            .with(console_layer)
            .with(file_layer);

        if subscriber.try_init().is_err() {
            eprintln!("日志系统初始化失败");
        }

        tracing::info!("日志文件: {}/orbit.log", app_dir_owned);
        std::mem::forget(_guard);
    });
}
