use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::Manager;

use crate::sidecar::{SpawnedSidecar, READY_TIMEOUT};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
enum SidecarStatus {
    #[default]
    Stopped,
    Starting,
    Running,
    Error,
}

#[derive(Debug, Clone, Serialize)]
struct SidecarState {
    status: SidecarStatus,
    executable_path: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    port: Option<u16>,
    base_url: Option<String>,
    token_configured: bool,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct SidecarConfig {
    executable_path: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    token_configured: bool,
}

#[derive(Debug, Clone, Serialize)]
struct SidecarSession {
    status: SidecarStatus,
    base_url: String,
    port: u16,
    token: String,
}

#[derive(Debug, Clone, Serialize)]
struct SidecarCommandError {
    code: &'static str,
    message: String,
}

#[derive(Default)]
struct SidecarRuntime {
    status: SidecarStatus,
    executable_path: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    port: Option<u16>,
    base_url: Option<String>,
    token: Option<String>,
    last_error: Option<String>,
    process: Option<SpawnedSidecar>,
}

impl SidecarRuntime {
    fn state(&self) -> SidecarState {
        SidecarState {
            status: self.status,
            executable_path: self.executable_path.clone(),
            data_dir: self.data_dir.clone(),
            port: self.port,
            base_url: self.base_url.clone(),
            token_configured: self.token.is_some(),
            last_error: self.last_error.clone(),
        }
    }

    fn config(&self) -> SidecarConfig {
        SidecarConfig {
            executable_path: self.executable_path.clone(),
            data_dir: self.data_dir.clone(),
            token_configured: self.token.is_some(),
        }
    }

    fn stop(&mut self) {
        if let Some(mut process) = self.process.take() {
            process.stop();
        }
        self.status = SidecarStatus::Stopped;
        self.port = None;
        self.base_url = None;
        self.token = None;
        self.last_error = None;
    }
}

fn poisoned() -> SidecarCommandError {
    SidecarCommandError {
        code: "state_poisoned",
        message: "sidecar state lock is poisoned".to_owned(),
    }
}

fn not_running(command: &str) -> SidecarCommandError {
    SidecarCommandError {
        code: "sidecar_not_running",
        message: format!("{command} requires a running sidecar"),
    }
}

fn internal(message: String) -> SidecarCommandError {
    SidecarCommandError {
        code: "internal_error",
        message,
    }
}

fn start_failed(message: String) -> SidecarCommandError {
    SidecarCommandError {
        code: "sidecar_start_failed",
        message,
    }
}

fn invalid_request(message: String) -> SidecarCommandError {
    SidecarCommandError {
        code: "invalid_request",
        message,
    }
}

#[tauri::command]
fn sidecar_status(
    state: tauri::State<'_, Mutex<SidecarRuntime>>,
) -> Result<SidecarState, SidecarCommandError> {
    let runtime = state.lock().map_err(|_| poisoned())?;
    Ok(runtime.state())
}

#[tauri::command]
fn sidecar_config(
    state: tauri::State<'_, Mutex<SidecarRuntime>>,
) -> Result<SidecarConfig, SidecarCommandError> {
    let runtime = state.lock().map_err(|_| poisoned())?;
    Ok(runtime.config())
}

#[tauri::command]
fn sidecar_session(
    state: tauri::State<'_, Mutex<SidecarRuntime>>,
) -> Result<SidecarSession, SidecarCommandError> {
    let runtime = state.lock().map_err(|_| poisoned())?;
    if runtime.status != SidecarStatus::Running {
        return Err(not_running("sidecar_session"));
    }
    let base_url = runtime
        .base_url
        .clone()
        .ok_or_else(|| internal("base_url is not set".to_owned()))?;
    let port = runtime
        .port
        .ok_or_else(|| internal("port is not set".to_owned()))?;
    let token = runtime
        .token
        .clone()
        .ok_or_else(|| internal("token is not set".to_owned()))?;
    Ok(SidecarSession {
        status: SidecarStatus::Running,
        base_url,
        port,
        token,
    })
}

#[tauri::command]
fn sidecar_stop(
    state: tauri::State<'_, Mutex<SidecarRuntime>>,
) -> Result<SidecarState, SidecarCommandError> {
    let mut runtime = state.lock().map_err(|_| poisoned())?;
    runtime.stop();
    Ok(runtime.state())
}

#[tauri::command]
async fn sidecar_start(
    state: tauri::State<'_, Mutex<SidecarRuntime>>,
    executable_path: Option<String>,
    data_dir: Option<String>,
) -> Result<SidecarState, SidecarCommandError> {
    let (executable, data_dir, token) = {
        let mut runtime = state.lock().map_err(|_| poisoned())?;
        if runtime.status == SidecarStatus::Running {
            let alive = runtime
                .process
                .as_mut()
                .map(|process| process.is_running())
                .unwrap_or(false);
            if alive {
                return Ok(runtime.state());
            }
            runtime.process = None;
        }

        let executable =
            resolve_executable(executable_path.as_deref(), runtime.executable_path.as_deref())
                .map_err(invalid_request)?;
        let data_dir = resolve_data_dir(data_dir.as_deref(), runtime.data_dir.as_deref())
            .map_err(invalid_request)?;
        runtime.executable_path = Some(executable.clone());
        runtime.data_dir = Some(data_dir.clone());
        runtime.status = SidecarStatus::Starting;
        runtime.last_error = None;
        runtime.port = None;
        runtime.base_url = None;
        let token = crate::sidecar::random_token();
        runtime.token = Some(token.clone());
        (executable, data_dir, token)
    };

    let spawned = tauri::async_runtime::spawn_blocking(move || {
        spawn_and_wait(executable, data_dir, &token)
    })
    .await
    .map_err(|error| start_failed(format!("sidecar startup task failed: {error}")))?;

    let mut runtime = state.lock().map_err(|_| poisoned())?;
    match spawned {
        Ok((process, host, port)) => {
            runtime.process = Some(process);
            runtime.status = SidecarStatus::Running;
            runtime.port = Some(port);
            runtime.base_url = Some(format!("http://{host}:{port}"));
            runtime.last_error = None;
            Ok(runtime.state())
        }
        Err(message) => {
            runtime.process = None;
            runtime.status = SidecarStatus::Error;
            runtime.port = None;
            runtime.base_url = None;
            runtime.token = None;
            runtime.last_error = Some(message.clone());
            Err(start_failed(message))
        }
    }
}

fn spawn_and_wait(
    executable: PathBuf,
    data_dir: PathBuf,
    token: &str,
) -> Result<(SpawnedSidecar, String, u16), String> {
    let mut process = SpawnedSidecar::spawn(executable, data_dir, token)?;
    match process.wait_ready(READY_TIMEOUT) {
        Ok((host, port)) => Ok((process, host, port)),
        Err(message) => {
            process.stop();
            Err(message)
        }
    }
}

fn resolve_executable(argument: Option<&str>, current: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(value) = argument {
        return existing_absolute_file(value, "executable");
    }
    if let Some(value) = std::env::var_os("HIVE_SERVER_EXE") {
        let value = value.to_string_lossy().into_owned();
        return existing_absolute_file(&value, "executable");
    }
    if let Some(value) = current {
        if value.is_file() {
            return Ok(value.to_path_buf());
        }
    }
    let desktop = std::env::current_exe()
        .map_err(|error| format!("cannot resolve desktop executable: {error}"))?;
    let directory = desktop
        .parent()
        .ok_or_else(|| "desktop executable has no parent directory".to_owned())?;
    let candidate = directory.join("hive-server.exe");
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(format!(
            "HIVE_SERVER_EXE is not set and no hive-server.exe found next to {}",
            directory.display()
        ))
    }
}

fn existing_absolute_file(value: &str, label: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(format!("{label} path must be absolute: {value}"));
    }
    if !path.is_file() {
        return Err(format!("{label} path is not a file: {value}"));
    }
    Ok(path)
}

fn resolve_data_dir(argument: Option<&str>, current: Option<&Path>) -> Result<PathBuf, String> {
    let candidate = if let Some(value) = argument {
        Some(PathBuf::from(value))
    } else if let Some(value) = std::env::var_os("HIVE_DATA_DIR") {
        Some(PathBuf::from(value))
    } else if let Some(value) = current {
        return Ok(value.to_path_buf());
    } else {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Some(base.join("HiveDesktop").join("data"))
    };

    let candidate = candidate.expect("data dir candidate is always present");
    let absolute = std::path::absolute(&candidate).map_err(|error| {
        format!(
            "cannot resolve data directory {}: {error}",
            candidate.display()
        )
    })?;
    std::fs::create_dir_all(&absolute).map_err(|error| {
        format!(
            "cannot create data directory {}: {error}",
            absolute.display()
        )
    })?;
    Ok(absolute)
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(Mutex::new(SidecarRuntime::default()))
        .invoke_handler(tauri::generate_handler![
            sidecar_status,
            sidecar_start,
            sidecar_stop,
            sidecar_session,
            sidecar_config
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Hive Desktop");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<Mutex<SidecarRuntime>>() {
                if let Ok(mut runtime) = state.lock() {
                    runtime.stop();
                }
            }
        }
    });
}
