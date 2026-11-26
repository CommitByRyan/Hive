use std::fs;
use std::future::{Future, IntoFuture};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hive_config::Config;
use hive_llm::{LlmError, ModelCatalog, UreqTransport};
use hive_runtime::RetentionPolicy;
use hive_server::{build_router, AppState, RuntimeConfig, RETENTION_PERIOD, TICK_PERIOD};
use hive_store::Store;

#[tokio::main]
async fn main() {
    let config = match Config::load() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("configuration error: {error}");
            std::process::exit(1);
        }
    };

    let db_path = match prepare_database(config.data_dir()) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("database preparation failed: {error}");
            std::process::exit(1);
        }
    };
    let mut store = match Store::open(&db_path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("failed to open store at {}: {error}", db_path.display());
            std::process::exit(1);
        }
    };

    let retention_policy = (config.retention_days() > 0).then(|| RetentionPolicy {
        days: config.retention_days(),
        archive_dir: config.archive_dir().to_path_buf(),
    });
    let startup = match hive_runtime::run_startup_with_retention(
        &mut store,
        hive_store::now_ms(),
        retention_policy.as_ref(),
    ) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("startup recovery failed: {error}");
            std::process::exit(1);
        }
    };
    if let Some(error) = &startup.retention_error {
        eprintln!("startup retention archive failed: {error}");
    }
    if startup.retention.archived_missions > 0 {
        eprintln!(
            "startup retention archived {} mission(s), {} event(s)",
            startup.retention.archived_missions, startup.retention.events_archived
        );
    }

    let mode = config.mode().to_string();
    let host = config.host().to_owned();
    let port = config.port();
    let token = std::env::var("HIVE_TOKEN")
        .ok()
        .filter(|value| !value.is_empty());
    let bind_addr = format!("{host}:{port}");
    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {bind_addr}: {error}");
            std::process::exit(1);
        }
    };
    let actual_port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(error) => {
            eprintln!("failed to read bound address for {bind_addr}: {error}");
            std::process::exit(1);
        }
    };

    let api_key = (!config.api_key().is_empty()).then(|| config.api_key().to_owned());
    let transport =
        match UreqTransport::for_base_url(config.base_url(), api_key, Duration::from_secs(10)) {
            Ok(transport) => Some(Arc::new(transport)),
            Err(error) => {
                eprintln!(
                    "model transport unavailable: {}",
                    catalog_failure_summary(&error)
                );
                None
            }
        };
    let catalog = catalog_for_startup(
        transport
            .as_ref()
            .map(|transport| transport.load_model_catalog())
            .unwrap_or_else(|| Err(LlmError::ModelCatalogUnavailable)),
    );
    let transport: Option<Arc<dyn hive_llm::ChatTransport + Send + Sync>> =
        transport.map(|transport| transport as Arc<dyn hive_llm::ChatTransport + Send + Sync>);
    let workspace_root = match resolve_workspace_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("failed to resolve worktree root: {error}");
            std::process::exit(1);
        }
    };
    let mut state = AppState::new(store, catalog, mode, host.clone(), actual_port)
        .with_token(token)
        .with_workspace_root(workspace_root);
    if let Some(transport) = transport {
        state = state.with_runtime(
            db_path.clone(),
            RuntimeConfig {
                model: config.model().to_owned(),
                max_parallel: config.max_parallel(),
                sandbox_dir: config.sandbox_dir().to_path_buf(),
                ..RuntimeConfig::default()
            },
            transport,
        );
    }
    state.start_tick_loop(TICK_PERIOD);
    if let Some(policy) = retention_policy {
        state.start_retention_loop(RETENTION_PERIOD, policy);
    }
    for error in state.recover_missions() {
        eprintln!("mission recovery failed: {error}");
    }

    let app = build_router(state.clone());
    println!("{}", ready_line(&host, actual_port));
    let _ = std::io::stdout().flush();
    eprintln!("hive-server listening on http://{host}:{actual_port}");
    if let Err(error) = serve_until_shutdown(listener, app).await {
        eprintln!("server error: {error}");
        std::process::exit(1);
    }
    eprintln!("hive-server stopped");
}

fn resolve_workspace_root() -> std::io::Result<PathBuf> {
    std::env::current_dir()
}

async fn serve_until_shutdown(
    listener: tokio::net::TcpListener,
    app: axum::Router,
) -> std::io::Result<()> {
    serve_with_shutdown(listener, app, shutdown_signal()).await
}

async fn serve_with_shutdown<F>(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    shutdown: F,
) -> std::io::Result<()>
where
    F: Future<Output = ()>,
{
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        let _ = shutdown_rx.await;
    });
    let server = server.into_future();
    tokio::pin!(server);
    tokio::pin!(shutdown);
    tokio::select! {
        result = &mut server => result,
        _ = &mut shutdown => {
            eprintln!("shutdown signal received; draining connections");
            let _ = shutdown_tx.send(());
            match tokio::time::timeout(Duration::from_secs(5), &mut server).await {
                Ok(result) => result,
                Err(_) => {
                    eprintln!("graceful shutdown timed out; exiting");
                    Ok(())
                }
            }
        }
    }
}

async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        eprintln!("failed to listen for Ctrl-C: {error}");
    }
}

fn ready_line(host: &str, port: u16) -> String {
    format!("HIVE_READY host={host} port={port}")
}

fn catalog_for_startup(result: Result<ModelCatalog, LlmError>) -> ModelCatalog {
    match result {
        Ok(catalog) => {
            eprintln!("model catalog loaded: {} model(s)", catalog.len());
            catalog
        }
        Err(error) => {
            eprintln!(
                "model catalog unavailable: {}; model execution is disabled",
                catalog_failure_summary(&error)
            );
            ModelCatalog::default()
        }
    }
}

fn catalog_failure_summary(error: &LlmError) -> String {
    match error {
        LlmError::Api { status, .. } => format!("HTTP {status}"),
        LlmError::Timeout => "request timed out".to_owned(),
        LlmError::Transport(_) => "transport request failed".to_owned(),
        _ => "invalid models response".to_owned(),
    }
}

fn prepare_database(data_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(data_dir).map_err(|error| {
        format!(
            "failed to create data directory {}: {error}",
            data_dir.display()
        )
    })?;
    let db_path = data_dir.join("hive.db");
    if !db_path.exists() {
        return Ok(db_path);
    }

    let metadata = fs::metadata(&db_path)
        .map_err(|error| format!("failed to inspect {}: {error}", db_path.display()))?;
    if metadata.len() == 0 {
        eprintln!(
            "database file {} is empty; starting from a fresh schema",
            db_path.display()
        );
        return Ok(db_path);
    }

    let current = hive_store::read_schema_version(&db_path).map_err(|error| {
        format!(
            "failed to read schema version from {}: {error}",
            db_path.display()
        )
    })?;
    if current > hive_store::SCHEMA_VERSION {
        return Err(format!(
            "database schema version {current} is newer than supported {}",
            hive_store::SCHEMA_VERSION
        ));
    }
    if current < hive_store::SCHEMA_VERSION {
        let backups = data_dir.join("backups");
        fs::create_dir_all(&backups).map_err(|error| {
            format!(
                "failed to create backup directory {}: {error}",
                backups.display()
            )
        })?;
        let backup = unique_backup_path(&backups, current, hive_store::now_ms());
        hive_store::backup_database(&db_path, &backup).map_err(|error| {
            format!(
                "failed to back up {} to {}: {error}",
                db_path.display(),
                backup.display()
            )
        })?;
        eprintln!("database backup written to {}", backup.display());
    }
    Ok(db_path)
}

fn unique_backup_path(backups: &Path, version: i64, timestamp_ms: i64) -> PathBuf {
    let base = format!("hive.db.bak-v{version}-{timestamp_ms}");
    let mut path = backups.join(&base);
    let mut suffix = 1_u32;
    while path.exists() {
        path = backups.join(format!("{base}-{suffix}"));
        suffix = suffix.saturating_add(1);
    }
    path
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use rusqlite::Connection;

    use super::*;

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let mut dir = std::env::temp_dir();
            dir.push(format!(
                "hive-server-startup-{name}-{}-{nanos}-{counter}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_database(path: &Path) {
        let store = Store::open(path).expect("create store");
        drop(store);
    }

    fn set_user_version(path: &Path, version: i64) {
        let conn = Connection::open(path).expect("open raw");
        conn.pragma_update(None, "user_version", version)
            .expect("set version");
    }

    #[test]
    fn older_schema_is_backed_up_before_serve() {
        let dir = TempDir::new("older");
        let data_dir = dir.path();
        let db_path = data_dir.join("hive.db");
        create_database(&db_path);
        set_user_version(&db_path, 5);
        let before = fs::read(&db_path).expect("read db");

        let prepared = prepare_database(data_dir).expect("prepare");
        assert_eq!(prepared, db_path);
        assert_eq!(fs::read(&db_path).expect("read db after"), before);

        let backups = data_dir.join("backups");
        let entries: Vec<PathBuf> = fs::read_dir(&backups)
            .expect("backups")
            .map(|entry| entry.expect("entry").path())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            hive_store::read_schema_version(&entries[0]).expect("backup version"),
            5
        );
    }

    #[test]
    fn current_schema_is_not_backed_up() {
        let dir = TempDir::new("current");
        let data_dir = dir.path();
        let db_path = data_dir.join("hive.db");
        create_database(&db_path);

        prepare_database(data_dir).expect("prepare");
        assert!(!data_dir.join("backups").exists());
    }

    #[test]
    fn newer_schema_refuses_to_start() {
        let dir = TempDir::new("newer");
        let data_dir = dir.path();
        let db_path = data_dir.join("hive.db");
        create_database(&db_path);
        set_user_version(&db_path, hive_store::SCHEMA_VERSION + 1);

        let error = prepare_database(data_dir).expect_err("future schema");
        assert!(error.contains("newer than supported"));
        assert!(!data_dir.join("backups").exists());
    }

    #[test]
    fn empty_database_file_is_treated_as_fresh() {
        let dir = TempDir::new("empty");
        let data_dir = dir.path();
        fs::write(data_dir.join("hive.db"), b"").expect("empty db");

        prepare_database(data_dir).expect("prepare");
        assert!(!data_dir.join("backups").exists());
    }

    #[tokio::test]
    async fn zero_port_binds_ephemeral_and_ready_line_reports_actual_port() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let port = listener.local_addr().expect("bound address").port();
        assert_ne!(port, 0);

        let line = ready_line("127.0.0.1", port);
        assert_eq!(line, format!("HIVE_READY host=127.0.0.1 port={port}"));
        assert_eq!(line.lines().count(), 1);
        assert!(!line.contains("token"));
    }

    #[test]
    fn startup_catalog_failure_keeps_an_explicitly_empty_catalog() {
        let secret = "catalog-secret";
        let error = LlmError::Transport(format!("request failed with {secret}"));
        assert!(!catalog_failure_summary(&error).contains(secret));
        assert!(catalog_for_startup(Err(error)).is_empty());
    }

    #[test]
    fn startup_catalog_success_preserves_real_models() {
        let catalog = ModelCatalog::from_json_str(
            r#"{"data":[{"id":"qoder-cn/hmodel","reasoning_levels":["low","high","max"]}]}"#,
        )
        .expect("catalog");
        let loaded = catalog_for_startup(Ok(catalog));
        assert!(loaded.contains("qoder-cn/hmodel"));
        assert!(loaded.supports_reasoning_level("qoder-cn/hmodel", "max"));
        assert!(!loaded.supports_reasoning_level("qoder-cn/hmodel", "xhigh"));
    }

    #[test]
    fn production_workspace_root_uses_project_root_not_sandbox() {
        let root = resolve_workspace_root().expect("current dir");
        assert_eq!(root, std::env::current_dir().expect("current dir"));
        assert_ne!(
            root.file_name().and_then(|name| name.to_str()),
            Some("sandbox")
        );
    }

    #[tokio::test]
    async fn graceful_shutdown_returns_when_signal_fires() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let port = listener.local_addr().expect("bound address").port();
        let state = AppState::new(
            Store::open_in_memory().expect("store"),
            ModelCatalog::new(),
            "demo".to_owned(),
            "127.0.0.1".to_owned(),
            port,
        );
        let app = build_router(state);
        let (signal, wait) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve_with_shutdown(listener, app, async move {
            let _ = wait.await;
        }));

        tokio::time::sleep(Duration::from_millis(50)).await;
        signal.send(()).expect("send shutdown signal");
        let result = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("server exits after shutdown")
            .expect("server task joins");
        assert!(result.is_ok());
    }
}
