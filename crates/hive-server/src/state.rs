use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hive_events::{EventBus, MissionFilter};
use hive_llm::{ChatTransport, Gateway, ModelCatalog};
use hive_runtime::{global_metrics, AgentDelta, RetentionPolicy};
use hive_store::Store;
use hive_types::MissionId;
use hive_types::{EventEnvelope, EventInput};
use tokio::sync::{broadcast, Semaphore};

use crate::error::ApiError;
use crate::runtime::{self, RuntimeConfig};
use crate::SSE_QUEUE_CAPACITY;

/// Default interval for the background routine/lease tick.
pub const TICK_PERIOD: Duration = Duration::from_secs(1);

/// Default interval for the low-frequency retention archive pass.
pub const RETENTION_PERIOD: Duration = Duration::from_secs(3600);

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub bus: Arc<EventBus>,
    pub events_tx: broadcast::Sender<EventEnvelope>,
    pub delta_tx: broadcast::Sender<AgentDelta>,
    pub latest_seq: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
    live: Arc<AtomicUsize>,
    pub catalog: ModelCatalog,
    pub(crate) db_path: Option<PathBuf>,
    pub(crate) runtime_config: Option<RuntimeConfig>,
    pub(crate) transport: Option<Arc<dyn ChatTransport + Send + Sync>>,
    pub(crate) missions: Arc<Mutex<HashMap<MissionId, Arc<runtime::MissionHandle>>>>,
    pub(crate) node_slots: Arc<Semaphore>,
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) merge_audit_fail: Arc<AtomicBool>,
    pub mode: String,
    pub host: String,
    pub port: u16,
    token: Option<Arc<str>>,
}

impl AppState {
    pub fn new(store: Store, catalog: ModelCatalog, mode: String, host: String, port: u16) -> Self {
        let (events_tx, _receiver) = broadcast::channel(SSE_QUEUE_CAPACITY);
        let (delta_tx, _receiver) = broadcast::channel(SSE_QUEUE_CAPACITY);
        let latest_seq = Arc::new(AtomicU64::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));
        let state = Self {
            store: Arc::new(Mutex::new(store)),
            bus: Arc::new(EventBus::new()),
            events_tx,
            delta_tx,
            latest_seq,
            shutdown: shutdown.clone(),
            live: Arc::new(AtomicUsize::new(1)),
            catalog,
            db_path: None,
            runtime_config: None,
            transport: None,
            missions: Arc::new(Mutex::new(HashMap::new())),
            node_slots: Arc::new(Semaphore::new(runtime::DEFAULT_GLOBAL_MAX_PARALLEL)),
            workspace_root: None,
            merge_audit_fail: Arc::new(AtomicBool::new(false)),
            mode,
            host,
            port,
            token: None,
        };
        state.refresh_latest_seq();
        global_metrics().set_approval_pending(0);
        state.start_event_bridge();
        state
    }

    /// Test-only seam for merge audit fault injection.
    ///
    /// When enabled, the next merge result audit write (`node.tool_result`) is
    /// rejected before touching the store, so the real merge outcome is
    /// preserved while `audit_error` is reported. Production paths never
    /// enable this flag.
    pub fn set_merge_audit_failure_for_testing(&self, enabled: bool) {
        self.merge_audit_fail.store(enabled, Ordering::Relaxed);
    }

    /// Configure the bearer token required for `/api/*` requests.
    ///
    /// An empty value disables token auth, preserving the loopback-only
    /// behaviour used by the console and existing tests.
    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token
            .filter(|value| !value.is_empty())
            .map(Arc::<str>::from);
        self
    }

    /// Set the repository root whose managed worktrees (`<root>/.hive/worktrees`)
    /// the Review endpoints list and inspect.
    pub fn with_workspace_root(mut self, root: PathBuf) -> Self {
        self.workspace_root = Some(root);
        self
    }

    pub(crate) fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub fn authentication_required(&self) -> bool {
        self.token.is_some()
            || self
                .host
                .parse::<IpAddr>()
                .map(|ip| !ip.is_loopback())
                .unwrap_or(true)
    }

    /// Attach the startup catalog to a gateway. An empty catalog rejects every
    /// model request before transport I/O; unsupported reasoning levels fail
    /// the same way.
    pub fn model_gateway<T: ChatTransport>(&self, gateway: Gateway<T>) -> Gateway<T> {
        gateway.with_model_catalog(self.catalog.clone())
    }

    pub fn with_runtime(
        mut self,
        db_path: PathBuf,
        config: RuntimeConfig,
        transport: Arc<dyn ChatTransport + Send + Sync>,
    ) -> Self {
        self.db_path = Some(db_path);
        self.node_slots = Arc::new(Semaphore::new(config.global_max_parallel.max(1)));
        self.runtime_config = Some(config);
        self.transport = Some(transport);
        self
    }

    pub fn start_mission(&self, mission_id: MissionId) -> Result<(), ApiError> {
        self.start_mission_inner(mission_id, false)
    }

    pub fn recover_mission(&self, mission_id: MissionId) -> Result<(), ApiError> {
        self.start_mission_inner(mission_id, true)
    }

    pub fn recover_missions(&self) -> Vec<ApiError> {
        let missions = self
            .store
            .lock()
            .map_err(|_| ApiError::store_lock())
            .and_then(|store| store.list_nonterminal_missions().map_err(ApiError::store));
        match missions {
            Ok(missions) => missions
                .into_iter()
                .filter_map(|mission| self.recover_mission(mission.mission_id).err())
                .collect(),
            Err(error) => vec![error],
        }
    }

    fn start_mission_inner(&self, mission_id: MissionId, recovery: bool) -> Result<(), ApiError> {
        if self.db_path.is_none() || self.runtime_config.is_none() || self.transport.is_none() {
            return Err(ApiError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "runtime_unavailable",
                "mission runtime is not configured",
            ));
        }
        {
            let missions = self.missions.lock().map_err(|_| ApiError::store_lock())?;
            if missions.contains_key(&mission_id) {
                return Err(ApiError::conflict(
                    "mission_already_active",
                    "mission is already active",
                ));
            }
        }
        let run_id = {
            let mut store = self.store.lock().map_err(|_| ApiError::store_lock())?;
            if recovery {
                let mission = store
                    .get_mission(mission_id)
                    .map_err(ApiError::store)?
                    .ok_or_else(|| {
                        ApiError::not_found("not_found", format!("mission {mission_id}"))
                    })?;
                if mission.state.is_terminal() {
                    return Ok(());
                }
                if mission.state == hive_types::MissionState::Queued {
                    Some(
                        store
                            .claim_mission_for_execution(mission_id, hive_store::now_ms())
                            .map_err(runtime::start_error)?
                            .1
                            .run_id,
                    )
                } else {
                    Some(runtime::active_run_id(&store, mission_id)?)
                }
            } else {
                Some(
                    store
                        .claim_mission_for_execution(mission_id, hive_store::now_ms())
                        .map_err(runtime::start_error)?
                        .1
                        .run_id,
                )
            }
        };
        runtime::spawn_mission(self.clone(), mission_id, run_id, recovery)
    }

    pub fn cancel_mission_handle(&self, mission_id: MissionId) {
        if let Ok(missions) = self.missions.lock() {
            if let Some(handle) = missions.get(&mission_id) {
                handle.cancel.cancel();
            }
        }
    }

    pub fn resume_mission_after_retry(&self, mission_id: MissionId) -> Result<(), ApiError> {
        self.recover_mission(mission_id)
    }

    pub fn plan_dependencies(
        &self,
        mission_id: MissionId,
    ) -> Result<HashMap<String, Vec<String>>, ApiError> {
        runtime::dependencies(self, mission_id)
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn broadcast(&self, envelope: &EventEnvelope) {
        self.latest_seq.store(envelope.seq, Ordering::Relaxed);
        self.bus.publish(envelope);
    }

    pub fn publish_delta(&self, delta: &AgentDelta) {
        let _ = self.delta_tx.send(delta.clone());
    }

    pub fn append_event(&self, input: &EventInput) -> Result<EventEnvelope, ApiError> {
        let mut store = self.store.lock().map_err(|_| ApiError::store_lock())?;
        let envelope = store.append_event(input).map_err(ApiError::store)?;
        drop(store);
        self.broadcast(&envelope);
        Ok(envelope)
    }

    pub fn current_latest_seq(&self) -> u64 {
        self.latest_seq.load(Ordering::Relaxed)
    }

    pub fn refresh_latest_seq(&self) -> u64 {
        let store = self.store.lock();
        let latest = match store {
            Ok(store) => store.latest_seq().unwrap_or(None).unwrap_or(0),
            Err(_) => self.current_latest_seq(),
        };
        self.latest_seq.store(latest, Ordering::Relaxed);
        latest
    }

    fn start_event_bridge(&self) {
        let subscriber = self
            .bus
            .subscribe(MissionFilter::All, SSE_QUEUE_CAPACITY * 4);
        let events_tx = self.events_tx.clone();
        let shutdown = self.shutdown.clone();
        tokio::task::spawn_blocking(move || {
            while !shutdown.load(Ordering::Relaxed) {
                if let Some(envelope) = subscriber.recv_timeout(Duration::from_millis(100)) {
                    let _ = events_tx.send(envelope);
                }
            }
        });
    }

    /// Start a stoppable background tick that fires due routines and reclaims
    /// expired leases once per `period`. The loop exits when this state is
    /// dropped (via the shared `shutdown` flag) and uses only async waits, so
    /// it leaves no blocking thread behind.
    pub fn start_tick_loop(&self, period: Duration) {
        let store = self.store.clone();
        let shutdown = self.shutdown.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let now_ms = hive_store::now_ms();
                if let Ok(mut guard) = store.lock() {
                    let _ = hive_runtime::tick_once(&mut guard, now_ms);
                }
            }
        });
    }

    /// Start a stoppable low-frequency retention loop. Each pass locks the
    /// store, archives expired terminal missions and logs failures without
    /// exiting the process. The loop exits when the owning state is dropped.
    pub fn start_retention_loop(&self, period: Duration, policy: RetentionPolicy) {
        let store = self.store.clone();
        let shutdown = self.shutdown.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let now_ms = hive_store::now_ms();
                if let Ok(mut guard) = store.lock() {
                    if let Err(error) = hive_runtime::retention_once(&mut guard, now_ms, &policy) {
                        eprintln!("retention archive failed: {error}");
                    }
                }
            }
        });
    }
}

impl Clone for AppState {
    fn clone(&self) -> Self {
        self.live.fetch_add(1, Ordering::Relaxed);
        Self {
            store: self.store.clone(),
            bus: self.bus.clone(),
            events_tx: self.events_tx.clone(),
            delta_tx: self.delta_tx.clone(),
            latest_seq: self.latest_seq.clone(),
            shutdown: self.shutdown.clone(),
            live: self.live.clone(),
            catalog: self.catalog.clone(),
            db_path: self.db_path.clone(),
            runtime_config: self.runtime_config.clone(),
            transport: self.transport.clone(),
            missions: self.missions.clone(),
            node_slots: self.node_slots.clone(),
            workspace_root: self.workspace_root.clone(),
            merge_audit_fail: self.merge_audit_fail.clone(),
            mode: self.mode.clone(),
            host: self.host.clone(),
            port: self.port,
            token: self.token.clone(),
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if self.live.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.shutdown.store(true, Ordering::Relaxed);
            if let Ok(missions) = self.missions.lock() {
                for handle in missions.values() {
                    handle.cancel.cancel();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(
            Store::open_in_memory().expect("store"),
            ModelCatalog::new(),
            "demo".to_owned(),
            "127.0.0.1".to_owned(),
            8765,
        )
    }

    #[tokio::test]
    async fn cloned_state_drop_does_not_signal_shutdown() {
        let state = state();
        let clone = state.clone();
        drop(clone);
        assert!(!state.shutdown.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn owner_drop_signals_shutdown() {
        let state = state();
        let shutdown = state.shutdown.clone();
        drop(state);
        assert!(shutdown.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn token_configuration_requires_authentication() {
        let state = state();
        assert!(!state.authentication_required());

        let state = state.with_token(Some("secret-token".to_owned()));
        assert!(state.authentication_required());
        assert_eq!(state.token(), Some("secret-token"));

        let state = state.with_token(Some(String::new()));
        assert!(!state.authentication_required());
        assert_eq!(state.token(), None);
    }

    #[tokio::test]
    async fn empty_catalog_builds_a_fail_closed_model_gateway() {
        use hive_llm::{ChatRequest, LlmError, Message, MockTransport};

        let state = state();
        let transport = MockTransport::default();
        let gateway = state.model_gateway(Gateway::new(transport));
        let request = ChatRequest::new("qoder-cn/hmodel", vec![Message::user("hi")]);
        let error = gateway.complete(&request).expect_err("catalog unavailable");
        assert!(matches!(error, LlmError::ModelCatalogUnavailable));
        assert_eq!(gateway.transport().request_count(), 0);
    }

    #[tokio::test]
    async fn configured_catalog_rejects_xhigh_before_model_io() {
        use hive_llm::{ChatRequest, LlmError, Message, MockTransport};

        let catalog = ModelCatalog::from_json_str(
            r#"{"data":[{"id":"qoder-cn/hmodel","reasoning_levels":["low","high","max"]}]}"#,
        )
        .expect("catalog");
        let state = AppState::new(
            Store::open_in_memory().expect("store"),
            catalog,
            "demo".to_owned(),
            "127.0.0.1".to_owned(),
            8765,
        );
        let transport = MockTransport::default();
        let gateway = state.model_gateway(Gateway::new(transport));
        let request = ChatRequest::new("qoder-cn/hmodel", vec![Message::user("hi")])
            .with_reasoning_effort("xhigh");
        let error = gateway.complete(&request).expect_err("unsupported effort");
        assert!(matches!(
            error,
            LlmError::UnsupportedReasoningEffort { level, .. } if level == "xhigh"
        ));
        assert_eq!(gateway.transport().request_count(), 0);
    }

    #[tokio::test]
    async fn explicit_workspace_root_survives_with_runtime() {
        use hive_llm::MockTransport;

        let explicit = std::env::temp_dir().join("b04-explicit-workspace-root");
        let state = state().with_workspace_root(explicit.clone()).with_runtime(
            PathBuf::from("db.sqlite"),
            RuntimeConfig {
                sandbox_dir: PathBuf::from("sandbox"),
                ..RuntimeConfig::default()
            },
            Arc::new(MockTransport::default()),
        );
        assert_eq!(state.workspace_root.as_deref(), Some(explicit.as_path()));
    }
}
