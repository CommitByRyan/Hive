use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
struct SidecarState {
    status: SidecarStatus,
    executable_path: Option<PathBuf>,
    port: Option<u16>,
    base_url: Option<String>,
    token_configured: bool,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SidecarStatus {
    Stopped,
    Starting,
    Running,
    Error,
}

#[derive(Debug, Clone, Serialize)]
struct SidecarCommandError {
    code: &'static str,
    message: String,
}

#[derive(Default)]
struct SharedState {
    inner: Option<SidecarState>,
}

fn initial_state() -> SidecarState {
    SidecarState {
        status: SidecarStatus::Stopped,
        executable_path: None,
        port: None,
        base_url: None,
        token_configured: false,
        last_error: None,
    }
}

fn locked_state(state: &Mutex<SharedState>) -> Result<SidecarState, SidecarCommandError> {
    state
        .lock()
        .map(|shared| shared.inner.clone().unwrap_or_else(initial_state))
        .map_err(|_| poisoned_state())
}

fn poisoned_state() -> SidecarCommandError {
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

fn invalid_path(path: &str) -> SidecarCommandError {
    SidecarCommandError {
        code: "invalid_executable_path",
        message: format!("executable path is empty or not absolute: {path}"),
    }
}

fn placeholder_command(
    state: &Mutex<SharedState>,
    command: &str,
    desired: SidecarStatus,
) -> Result<SidecarState, SidecarCommandError> {
    let mut shared = state.lock().map_err(|_| poisoned_state())?;
    let mut next = shared.inner.clone().unwrap_or_else(initial_state);
    if desired == SidecarStatus::Running {
        if next.executable_path.as_deref().map(Path::is_file) != Some(true) {
            return Err(invalid_path(
                next.executable_path
                    .as_ref()
                    .and_then(|path| path.to_str())
                    .unwrap_or(""),
            ));
        }
    } else if next.status != SidecarStatus::Running {
        return Err(not_running(command));
    }
    next.status = desired;
    next.last_error = None;
    shared.inner = Some(next.clone());
    Ok(next)
}

#[tauri::command]
fn sidecar_status(
    state: tauri::State<'_, Mutex<SharedState>>,
) -> Result<SidecarState, SidecarCommandError> {
    locked_state(&state)
}

#[tauri::command]
fn sidecar_start(
    state: tauri::State<'_, Mutex<SharedState>>,
    executable_path: Option<String>,
    port: Option<u16>,
    token: Option<String>,
) -> Result<SidecarState, SidecarCommandError> {
    let mut shared = state.lock().map_err(|_| poisoned_state())?;
    let mut next = shared.inner.clone().unwrap_or_else(initial_state);
    if let Some(path) = executable_path {
        let path = PathBuf::from(path);
        if path.as_os_str().is_empty() || !path.is_absolute() {
            return Err(invalid_path(path.to_string_lossy().as_ref()));
        }
        next.executable_path = Some(path);
    }
    if let Some(port) = port {
        next.port = Some(port);
    }
    next.token_configured = token.as_deref().is_some_and(|value| !value.is_empty());
    let executable_is_file = next
        .executable_path
        .as_deref()
        .map(Path::is_file)
        .unwrap_or(false);
    if !executable_is_file {
        next.status = SidecarStatus::Error;
        next.last_error = Some("executable path is not configured or not found".to_owned());
    } else {
        next.status = SidecarStatus::Starting;
        next.last_error = Some("F01 provides process startup scaffolding only".to_owned());
    }
    shared.inner = Some(next.clone());
    Ok(next)
}

#[tauri::command]
fn sidecar_stop(
    state: tauri::State<'_, Mutex<SharedState>>,
) -> Result<SidecarState, SidecarCommandError> {
    placeholder_command(&state, "sidecar_stop", SidecarStatus::Stopped)
}

#[tauri::command]
fn sidecar_config() -> Result<SidecarConfig, SidecarCommandError> {
    Ok(SidecarConfig::default())
}

#[derive(Debug, Clone, Serialize)]
struct SidecarConfig {
    executable_path: Option<PathBuf>,
    port: Option<u16>,
    data_dir: Option<PathBuf>,
    token_configured: bool,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        Self {
            executable_path: None,
            port: None,
            data_dir: None,
            token_configured: false,
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .manage(Mutex::new(SharedState::default()))
        .invoke_handler(tauri::generate_handler![
            sidecar_status,
            sidecar_start,
            sidecar_stop,
            sidecar_config
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Hive Desktop");
}
