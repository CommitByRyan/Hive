use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const READY_TIMEOUT: Duration = Duration::from_secs(20);

pub fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::getrandom(&mut bytes).expect("operating system RNG unavailable");
    hex_encode(&bytes)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

enum ReadyOutcome {
    Ready { host: String, port: u16 },
    Exited { status: Option<i32>, stderr: String },
}

pub struct SpawnedSidecar {
    child: Child,
    #[cfg(windows)]
    job: JobObject,
    ready_rx: Receiver<ReadyOutcome>,
}

impl SpawnedSidecar {
    pub fn spawn(executable: PathBuf, data_dir: PathBuf, token: &str) -> Result<Self, String> {
        if !executable.is_file() {
            return Err(format!(
                "hive-server executable not found: {}",
                executable.display()
            ));
        }
        let mut command = Command::new(&executable);
        command
            .env("HIVE_HOST", "127.0.0.1")
            .env("HIVE_PORT", "0")
            .env("HIVE_TOKEN", token)
            .env("HIVE_DATA_DIR", &data_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);

        let mut child = command
            .spawn()
            .map_err(|error| format!("failed to spawn hive-server: {error}"))?;

        #[cfg(windows)]
        let job = match JobObject::create() {
            Ok(job) => job,
            Err(error) => {
                terminate_child(&mut child);
                return Err(format!("failed to create job object: {error}"));
            }
        };
        #[cfg(windows)]
        if let Err(error) = job.assign(child.as_raw_handle() as HANDLE) {
            terminate_child(&mut child);
            return Err(format!(
                "failed to assign hive-server to job object: {error}"
            ));
        }

        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                terminate_child(&mut child);
                return Err("failed to capture hive-server stdout".to_owned());
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                terminate_child(&mut child);
                return Err("failed to capture hive-server stderr".to_owned());
            }
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || watch_ready(stdout, stderr, tx));

        Ok(Self {
            child,
            #[cfg(windows)]
            job,
            ready_rx: rx,
        })
    }

    pub fn wait_ready(&self, timeout: Duration) -> Result<(String, u16), String> {
        match self.ready_rx.recv_timeout(timeout) {
            Ok(ReadyOutcome::Ready { host, port }) => Ok((host, port)),
            Ok(ReadyOutcome::Exited { status, stderr }) => {
                let suffix = status
                    .map(|code| format!(" (exit code {code})"))
                    .unwrap_or_default();
                Err(format!("hive-server exited before ready{suffix}: {stderr}"))
            }
            Err(RecvTimeoutError::Timeout) => {
                Err("timed out waiting for HIVE_READY from hive-server".to_owned())
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err("hive-server stdout reader stopped before ready".to_owned())
            }
        }
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        #[cfg(windows)]
        self.job.terminate();
        let _ = self.child.wait();
    }
}

fn terminate_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn watch_ready(
    stdout: std::process::ChildStdout,
    stderr: std::process::ChildStderr,
    tx: mpsc::Sender<ReadyOutcome>,
) {
    let stderr_buffer = Arc::new(Mutex::new(BoundedText::new(64 * 1024)));
    let stderr_worker = stderr_buffer.clone();
    std::thread::spawn(move || drain_stderr(stderr, stderr_worker));

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut sent_ready = false;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                if sent_ready {
                    continue;
                }
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("HIVE_READY ") {
                    if let Some((host, port)) = parse_ready(rest) {
                        sent_ready = true;
                        if tx.send(ReadyOutcome::Ready { host, port }).is_err() {
                            return;
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    if !sent_ready {
        let stderr_text = stderr_buffer
            .lock()
            .map(|buffer| buffer.as_str().to_owned())
            .unwrap_or_default();
        let _ = tx.send(ReadyOutcome::Exited {
            status: None,
            stderr: sanitize_stderr(&stderr_text),
        });
    }
}

fn drain_stderr(mut stderr: std::process::ChildStderr, buffer: Arc<Mutex<BoundedText>>) {
    let mut chunk = [0_u8; 4096];
    loop {
        match stderr.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                let text = String::from_utf8_lossy(&chunk[..read]);
                if let Ok(mut guard) = buffer.lock() {
                    guard.push(&text);
                }
            }
            Err(_) => break,
        }
    }
}

fn parse_ready(rest: &str) -> Option<(String, u16)> {
    let mut host = None;
    let mut port = None;
    for token in rest.split_whitespace() {
        if let Some(value) = token.strip_prefix("host=") {
            host = Some(value.to_owned());
        } else if let Some(value) = token.strip_prefix("port=") {
            port = value.parse::<u16>().ok();
        }
    }
    Some((host?, port?))
}

fn sanitize_stderr(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let text = text.trim();
    if text.chars().count() <= 512 {
        text.to_owned()
    } else {
        text.chars().take(512).collect()
    }
}

struct BoundedText {
    text: String,
    max_bytes: usize,
}

impl BoundedText {
    fn new(max_bytes: usize) -> Self {
        Self {
            text: String::new(),
            max_bytes,
        }
    }

    fn push(&mut self, chunk: &str) {
        self.text.push_str(chunk);
        truncate_front(&mut self.text, self.max_bytes);
    }

    fn as_str(&self) -> &str {
        &self.text
    }
}

fn truncate_front(text: &mut String, keep_bytes: usize) {
    if text.len() <= keep_bytes {
        return;
    }
    let mut offset = text.len() - keep_bytes;
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    text.drain(..offset);
}

#[cfg(windows)]
struct JobObject(HANDLE);

#[cfg(windows)]
impl JobObject {
    fn create() -> std::io::Result<Self> {
        use std::mem::size_of;

        unsafe {
            let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let result = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if result == 0 {
                let error = std::io::Error::last_os_error();
                CloseHandle(handle);
                return Err(error);
            }
            Ok(Self(handle))
        }
    }

    fn assign(&self, process: HANDLE) -> std::io::Result<()> {
        unsafe {
            if AssignProcessToJobObject(self.0, process) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        }
    }

    fn terminate(&self) {
        unsafe {
            TerminateJobObject(self.0, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// The owned kernel handle is safe to move/share between threads: every operation
// goes through Win32, and the handle is closed exactly once in Drop.
#[cfg(windows)]
unsafe impl Send for JobObject {}
#[cfg(windows)]
unsafe impl Sync for JobObject {}
