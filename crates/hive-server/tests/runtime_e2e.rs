use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use hive_llm::{
    ChatRequest, ChatTransport, HttpResponse, LlmError, MockResponse, MockTransport, ModelCatalog,
    ModelEntry, RetryPolicy,
};
use hive_runtime::AgentDeltaKind;
use hive_server::{build_router, AppState, RuntimeConfig};
use hive_store::{
    AgentSessionState, BudgetDimension, BudgetLimits, LeaseGuard, MissionPlanInput,
    MissionPlanNode, MissionUsageInput, NewAgentSession, Store,
};
use hive_types::{
    AttemptNo, EventId, EventInput, EventKind, LeaseToken, MissionId, MissionState, NodeId,
    NodeState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let mut path = std::env::temp_dir();
        path.push(format!(
            "hive-server-runtime-{name}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn catalog() -> ModelCatalog {
    ModelCatalog::from_entries(vec![ModelEntry {
        id: "mock-model".to_owned(),
        reasoning: Some(true),
        reasoning_levels: vec!["high".to_owned(), "max".to_owned()],
        ..ModelEntry::default()
    }])
}

fn config(dir: &TempDir) -> RuntimeConfig {
    RuntimeConfig {
        model: "mock-model".to_owned(),
        planner_reasoning_effort: "max".to_owned(),
        max_parallel: 2,
        global_max_parallel: 4,
        retry_budget: 0,
        retry_policy: RetryPolicy::immediate(0),
        sandbox_dir: dir.path().join("sandbox"),
    }
}

fn app_for(
    dir: &TempDir,
    store: Store,
    model_catalog: ModelCatalog,
    runtime_config: RuntimeConfig,
    transport: Arc<dyn ChatTransport + Send + Sync>,
) -> (AppState, Router) {
    let state = AppState::new(
        store,
        model_catalog,
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_runtime(dir.path().join("hive.db"), runtime_config, transport);
    let app = build_router(state.clone());
    (state, app)
}

fn mock_app(
    dir: &TempDir,
    transport: Arc<MockTransport>,
    runtime_config: RuntimeConfig,
) -> (AppState, Router) {
    let store = Store::open(&dir.path().join("hive.db")).expect("store");
    app_for(dir, store, catalog(), runtime_config, transport)
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn post_json(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn json_body(response: axum::response::Response) -> Value {
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        panic!(
            "expected JSON body, status {status}: {}",
            String::from_utf8_lossy(&bytes)
        )
    })
}

async fn create_mission(app: &Router, goal: &str) -> Value {
    let response = app
        .clone()
        .oneshot(post_json("/api/missions", json!({ "goal": goal })))
        .await
        .expect("create mission");
    assert_eq!(response.status(), StatusCode::CREATED);
    json_body(response).await
}

async fn wait_for<F>(mut condition: F)
where
    F: FnMut() -> bool,
{
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("condition reached within timeout");
}

async fn wait_mission(state: &AppState, mission_id: MissionId, expected: MissionState) {
    wait_for(|| {
        state
            .store
            .lock()
            .expect("store lock")
            .get_mission(mission_id)
            .expect("mission")
            .is_some_and(|mission| mission.state == expected)
    })
    .await;
}

async fn detail(app: &Router, mission_id: MissionId) -> Value {
    let response = app
        .clone()
        .oneshot(get(&format!("/api/missions/{mission_id}")))
        .await
        .expect("mission detail");
    assert_eq!(response.status(), StatusCode::OK);
    json_body(response).await
}

fn planner_plan(dependent: bool) -> Value {
    json!({
        "steps": [
            {"title": "research", "agent": "scout", "instruction": "inspect", "depends_on": []},
            {"title": "build", "agent": "builder", "instruction": "build", "depends_on": if dependent { vec![0] } else { vec![] }}
        ]
    })
}

fn completion_body(content: &str, usage: u64) -> String {
    json!({
        "id": "chatcmpl-runtime",
        "object": "chat.completion",
        "model": "mock-model",
        "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": content}}],
        "usage": {"prompt_tokens": usage / 2, "completion_tokens": usage - usage / 2, "total_tokens": usage}
    })
    .to_string()
}

fn completion(content: &str, usage: u64) -> MockResponse {
    MockResponse::text(200, completion_body(content, usage))
}

fn sse_completion() -> String {
    [
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hello \"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"world\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"stop\",\"delta\":{}}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":4,\"total_tokens\":8}}\n\n",
        "data: [DONE]\n\n",
    ]
    .concat()
}

fn streaming_completion() -> MockResponse {
    MockResponse::sse(vec![sse_completion()])
}

#[tokio::test]
async fn goal_runs_planner_dag_agent_transcript_and_delta_end_to_end() {
    let dir = TempDir::new("e2e");
    let transport = Arc::new(
        MockTransport::new(vec![
            completion(&planner_plan(true).to_string(), 10),
            streaming_completion(),
            streaming_completion(),
        ])
        .with_streaming(),
    );
    let (state, app) = mock_app(&dir, transport.clone(), config(&dir));
    let mut deltas = state.delta_tx.subscribe();

    let created = create_mission(&app, "ship a verified feature").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("mission id"))
        .expect("mission id");
    let duplicate = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/start"),
            json!({}),
        ))
        .await
        .expect("duplicate start");
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let duplicate_body = json_body(duplicate).await;
    assert_eq!(duplicate_body["error"]["code"], "mission_already_active");

    wait_mission(&state, mission_id, MissionState::Done).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let detail = detail(&app, mission_id).await;
    let nodes = detail["nodes"].as_array().expect("nodes");
    assert_eq!(nodes.len(), 2);
    assert!(nodes.iter().all(|node| node["state"] == "succeeded"));
    let dependent = nodes
        .iter()
        .find(|node| node["deps"].as_array().is_some_and(|deps| !deps.is_empty()))
        .expect("dependent node");
    let root = nodes
        .iter()
        .find(|node| node["deps"].as_array().is_some_and(Vec::is_empty))
        .expect("root node");
    assert_eq!(dependent["deps"][0], root["id"]);

    let kinds = detail["events"]
        .as_array()
        .expect("events")
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect::<Vec<_>>();
    for expected in [
        "mission.created",
        "plan.created",
        "mission.started",
        "node.started",
        "node.succeeded",
        "mission.done",
    ] {
        assert!(kinds.contains(&expected), "missing {expected}: {kinds:?}");
    }
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == "mission.started")
            .count(),
        1
    );

    let transcript = app
        .clone()
        .oneshot(get(&format!("/api/missions/{mission_id}/transcript")))
        .await
        .expect("transcript");
    let transcript = json_body(transcript).await;
    let turns = transcript["turns"].as_array().expect("turns");
    assert_eq!(turns.len(), 2);
    for turn in turns {
        assert_eq!(turn["messages"][0]["role"], "assistant");
        assert_eq!(turn["messages"][0]["content"], "hello world");
    }

    let mut received = Vec::new();
    loop {
        match deltas.try_recv() {
            Ok(delta) => received.push(delta),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty) => break,
            Err(error) => panic!("delta stream failed: {error}"),
        }
    }
    assert!(received.iter().any(|delta| {
        delta.kind == AgentDeltaKind::Text && delta.delta.as_deref() == Some("hello ")
    }));
    assert!(received.iter().any(|delta| {
        delta.kind == AgentDeltaKind::Text && delta.delta.as_deref() == Some("world")
    }));
    assert!(received
        .iter()
        .any(|delta| delta.kind == AgentDeltaKind::Finish));
    assert!(received.iter().all(|delta| delta.mission_id == mission_id));

    let store = state.store.lock().expect("store lock");
    assert_eq!(
        store
            .get_budget("mission", &mission_id.to_string(), BudgetDimension::Tokens)
            .expect("budget")
            .expect("row")
            .consumed,
        10
    );
    assert_eq!(
        store
            .get_budget(
                "mission",
                &mission_id.to_string(),
                BudgetDimension::Requests
            )
            .expect("budget")
            .expect("row")
            .consumed,
        1
    );
    assert_eq!(transport.request_count(), 3);
    assert!(transport
        .requests()
        .iter()
        .all(|request| request.reasoning_effort.as_deref() != Some("xhigh")));
}

struct ControlledTransport {
    requests: AtomicUsize,
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

struct FollowUpTransport {
    planners: AtomicUsize,
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl ControlledTransport {
    fn new() -> (Arc<Self>, Arc<Mutex<mpsc::Receiver<()>>>, mpsc::Sender<()>) {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        (
            Arc::new(Self {
                requests: AtomicUsize::new(0),
                started: started_tx,
                release: Mutex::new(release_rx),
            }),
            Arc::new(Mutex::new(started_rx)),
            release_tx,
        )
    }
}

impl ChatTransport for ControlledTransport {
    fn send(&self, _request: &ChatRequest) -> Result<HttpResponse, LlmError> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        Ok(HttpResponse::new(
            200,
            completion_body(&planner_plan(true).to_string(), 10),
        ))
    }

    fn supports_streaming(&self) -> bool {
        true
    }

    fn stream(
        &self,
        _request: &ChatRequest,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), LlmError>,
    ) -> Result<(), LlmError> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.started.send(()).expect("started receiver");
        self.release
            .lock()
            .expect("release lock")
            .recv()
            .expect("release worker");
        sink(sse_completion().as_bytes())
    }
}

async fn recv_started(started: &Arc<Mutex<mpsc::Receiver<()>>>) {
    let started = Arc::clone(started);
    tokio::time::timeout(
        Duration::from_secs(5),
        tokio::task::spawn_blocking(move || started.lock().expect("started lock").recv()),
    )
    .await
    .expect("worker starts within timeout")
    .expect("blocking task joins")
    .expect("worker started");
}

impl ChatTransport for FollowUpTransport {
    fn send(&self, _request: &ChatRequest) -> Result<HttpResponse, LlmError> {
        let call = self.planners.fetch_add(1, Ordering::SeqCst);
        let plan = if call == 0 {
            planner_plan(true)
        } else {
            json!({"steps": [{"title": "follow up", "agent": "operator", "instruction": "apply the follow-up", "depends_on": []}]})
        };
        Ok(HttpResponse::new(
            200,
            completion_body(&plan.to_string(), 10),
        ))
    }

    fn supports_streaming(&self) -> bool {
        true
    }

    fn stream(
        &self,
        _request: &ChatRequest,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), LlmError>,
    ) -> Result<(), LlmError> {
        self.started.send(()).expect("started receiver");
        self.release
            .lock()
            .expect("release lock")
            .recv()
            .expect("release worker");
        sink(sse_completion().as_bytes())
    }
}

#[tokio::test]
async fn user_message_queues_a_new_run_and_replans_with_plan_revised() {
    let dir = TempDir::new("follow-up");
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let transport = Arc::new(FollowUpTransport {
        planners: AtomicUsize::new(0),
        started: started_tx,
        release: Mutex::new(release_rx),
    });
    let started = Arc::new(Mutex::new(started_rx));
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        catalog(),
        config(&dir),
        transport,
    );
    let created = create_mission(&app, "initial goal").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("mission id"))
        .expect("mission id");
    recv_started(&started).await;

    let message = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/messages"),
            json!({ "content": "also verify the result" }),
        ))
        .await
        .expect("append message");
    assert_eq!(message.status(), StatusCode::CREATED);
    let queued = detail(&app, mission_id).await;
    assert_eq!(queued["runs"].as_array().expect("runs").len(), 2);
    assert!(queued["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .any(|run| run["state"] == "created"));

    release_tx.send(()).expect("release initial node one");
    recv_started(&started).await;
    release_tx.send(()).expect("release initial node two");
    recv_started(&started).await;
    release_tx.send(()).expect("release follow-up node");
    wait_mission(&state, mission_id, MissionState::Done).await;

    let detail = detail(&app, mission_id).await;
    let runs = detail["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| run["state"] == "done"));
    assert_ne!(runs[0]["id"], runs[1]["id"]);
    let events = detail["events"].as_array().expect("events");
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "plan.created")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "plan.revised")
            .count(),
        1
    );
    assert!(events.iter().any(|event| {
        event["kind"] == "message.user" && event["payload"]["content"] == "also verify the result"
    }));
}

#[tokio::test]
async fn mission_stream_emits_real_agent_delta_frames() {
    let dir = TempDir::new("delta-sse");
    let (transport, started, release) = ControlledTransport::new();
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        catalog(),
        config(&dir),
        transport,
    );
    let created = create_mission(&app, "stream token deltas").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("mission id"))
        .expect("mission id");
    recv_started(&started).await;

    let stream = app
        .clone()
        .oneshot(get(&format!("/api/missions/{mission_id}/stream")))
        .await
        .expect("delta stream");
    assert_eq!(stream.status(), StatusCode::OK);
    let mut body = stream.into_body();
    release.send(()).expect("release first node");

    let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .expect("delta frame timeout")
        .expect("delta frame")
        .expect("delta data")
        .into_data()
        .expect("delta bytes");
    let frame = String::from_utf8_lossy(&frame);
    assert!(frame.contains("event: agent.delta"), "frame: {frame}");
    assert!(frame.contains("\"delta\":\"hello \""), "frame: {frame}");
    assert!(
        !frame.contains("id:"),
        "delta frames must not carry event ids"
    );

    recv_started(&started).await;
    let cancel = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/cancel"),
            json!({}),
        ))
        .await
        .expect("cancel");
    assert_eq!(cancel.status(), StatusCode::OK);
    release.send(()).expect("release cancelled node");
    wait_mission(&state, mission_id, MissionState::Cancelled).await;
}

#[tokio::test]
async fn pause_waits_for_the_node_boundary_and_resume_continues_the_dag() {
    let dir = TempDir::new("pause");
    let (transport, started, release) = ControlledTransport::new();
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        catalog(),
        config(&dir),
        transport,
    );
    let created = create_mission(&app, "pause at a node boundary").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("mission id"))
        .expect("mission id");
    recv_started(&started).await;

    let pause = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/pause"),
            json!({}),
        ))
        .await
        .expect("pause");
    assert_eq!(pause.status(), StatusCode::OK);
    release.send(()).expect("release first node");
    wait_for(|| {
        let store = state.store.lock().expect("store lock");
        let aggregate = store
            .get_mission_aggregate(mission_id)
            .expect("aggregate")
            .expect("mission");
        aggregate
            .nodes
            .iter()
            .filter(|node| node.state == NodeState::Succeeded)
            .count()
            == 1
            && aggregate
                .nodes
                .iter()
                .any(|node| node.state == NodeState::Ready)
    })
    .await;
    assert!(started.lock().expect("started lock").try_recv().is_err());
    assert_eq!(
        state
            .store
            .lock()
            .expect("store lock")
            .get_mission(mission_id)
            .expect("mission")
            .expect("row")
            .state,
        MissionState::Paused
    );

    let resume = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/resume"),
            json!({}),
        ))
        .await
        .expect("resume");
    assert_eq!(resume.status(), StatusCode::OK);
    recv_started(&started).await;
    release.send(()).expect("release second node");
    wait_mission(&state, mission_id, MissionState::Done).await;

    let detail = detail(&app, mission_id).await;
    assert_eq!(
        detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|event| event["kind"] == "node.started")
            .count(),
        2
    );
}

#[tokio::test]
async fn cancel_signals_the_worker_and_cascades_without_starting_downstream() {
    let dir = TempDir::new("cancel");
    let (transport, started, release) = ControlledTransport::new();
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        catalog(),
        config(&dir),
        transport,
    );
    let created = create_mission(&app, "cancel an active node").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("mission id"))
        .expect("mission id");
    recv_started(&started).await;

    let cancel = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/cancel"),
            json!({}),
        ))
        .await
        .expect("cancel");
    assert_eq!(cancel.status(), StatusCode::OK);
    release.send(()).expect("release cancelled worker");
    wait_mission(&state, mission_id, MissionState::Cancelled).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let detail = detail(&app, mission_id).await;
    assert!(detail["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .all(|node| node["state"] == "cancelled"));
    assert_eq!(
        detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|event| event["kind"] == "node.started")
            .count(),
        1
    );
    assert!(started.lock().expect("started lock").try_recv().is_err());
}

fn plan_input(nodes: &[NodeId], dependent: bool) -> MissionPlanInput {
    let steps = nodes
        .iter()
        .enumerate()
        .map(|(index, node_id)| {
            json!({
                "node_id": node_id.to_string(),
                "title": format!("step {index}"),
                "agent": if index == 0 { "scout" } else { "builder" },
                "model": "mock-model",
                "objective": "resume the persisted plan",
                "depends_on": if dependent && index > 0 { vec![nodes[index - 1].to_string()] } else { vec![] },
                "retry_budget": 0,
                "workspace_root": null,
            })
        })
        .collect::<Vec<_>>();
    MissionPlanInput {
        plan_id: "persisted-plan".to_owned(),
        nodes: nodes
            .iter()
            .enumerate()
            .map(|(index, node_id)| MissionPlanNode {
                node_id: *node_id,
                deps: if dependent && index > 0 {
                    vec![nodes[index - 1]]
                } else {
                    Vec::new()
                },
                retry_budget: 0,
            })
            .collect(),
        steps: Value::Array(steps),
        usage: MissionUsageInput {
            prompt_tokens: 5,
            completion_tokens: 5,
            total_tokens: 10,
            requests: 1,
        },
        degradation: None,
    }
}

#[tokio::test]
async fn restart_rebuilds_the_plan_and_drives_the_remaining_node() {
    let dir = TempDir::new("recovery");
    let db_path = dir.path().join("hive.db");
    let (mission_id, node_id) = {
        let mut store = Store::open(&db_path).expect("store");
        let mission = store
            .create_mission("recovery", "resume", 1)
            .expect("mission");
        let (_, run) = store
            .claim_mission_for_execution(mission.mission_id, 2)
            .expect("claim");
        let node_id = NodeId::new();
        store
            .install_mission_plan(
                mission.mission_id,
                run.run_id,
                &plan_input(&[node_id], false),
                3,
            )
            .expect("plan");
        (mission.mission_id, node_id)
    };
    let transport = Arc::new(MockTransport::new(vec![streaming_completion()]).with_streaming());
    let store = Store::open(&db_path).expect("reopen");
    let (state, app) = app_for(&dir, store, catalog(), config(&dir), transport.clone());

    assert!(state.recover_missions().is_empty());
    wait_mission(&state, mission_id, MissionState::Done).await;
    let detail = detail(&app, mission_id).await;
    assert_eq!(detail["nodes"][0]["id"], node_id.to_string());
    assert_eq!(detail["nodes"][0]["state"], "succeeded");
    assert_eq!(transport.request_count(), 1, "recovery must not replan");
}

#[tokio::test]
async fn restart_without_steps_fails_closed_before_model_io() {
    let dir = TempDir::new("missing-steps");
    let db_path = dir.path().join("hive.db");
    let mission_id = {
        let mut store = Store::open(&db_path).expect("store");
        let mission = store
            .create_mission("legacy", "unknown plan", 1)
            .expect("mission");
        let run = store.create_run(mission.mission_id, 2).expect("run");
        store
            .transition_mission(mission.mission_id, MissionState::Planning, 2)
            .expect("planning");
        store
            .transition_mission(mission.mission_id, MissionState::Running, 3)
            .expect("running");
        store
            .append_event(&EventInput {
                event_id: EventId::new(),
                kind: EventKind::PlanCreated,
                mission_id: mission.mission_id,
                run_id: Some(run.run_id),
                node_id: None,
                session_id: None,
                attempt_no: None,
                trace_id: None,
                payload: json!({"plan_id": "legacy-plan", "nodes": []}),
            })
            .expect("legacy plan");
        mission.mission_id
    };
    let transport = Arc::new(MockTransport::default());
    let store = Store::open(&db_path).expect("reopen");
    let (state, _app) = app_for(&dir, store, catalog(), config(&dir), transport.clone());

    assert!(state.recover_missions().is_empty());
    wait_mission(&state, mission_id, MissionState::Failed).await;
    assert_eq!(transport.request_count(), 0);
    let events = state
        .store
        .lock()
        .expect("store lock")
        .read_all_events()
        .expect("events");
    assert!(events.iter().any(|event| {
        event.kind == EventKind::MissionFailed && event.payload["reason"] == "plan_steps_missing"
    }));
}

#[tokio::test]
async fn retry_ready_node_starts_a_new_agent_session_and_attempt() {
    let dir = TempDir::new("retry");
    let db_path = dir.path().join("hive.db");
    let (mission_id, node_id, old_session_id) = {
        let mut store = Store::open(&db_path).expect("store");
        let mission = store.create_mission("retry", "retry", 1).expect("mission");
        let (_, run) = store
            .claim_mission_for_execution(mission.mission_id, 2)
            .expect("claim");
        let node_id = NodeId::new();
        store
            .install_mission_plan(
                mission.mission_id,
                run.run_id,
                &plan_input(&[node_id], false),
                3,
            )
            .expect("plan");
        let old_session = store
            .create_agent_session(&NewAgentSession {
                mission_id: mission.mission_id,
                run_id: Some(run.run_id),
                node_id,
                role: "scout",
                model: "mock-model",
                system_prompt: "old attempt",
                now_ms: 4,
            })
            .expect("old session");
        store
            .transition_node_and_emit(
                node_id,
                NodeState::Ready,
                &EventInput {
                    event_id: EventId::new(),
                    kind: EventKind::NodeReady,
                    mission_id: mission.mission_id,
                    run_id: Some(run.run_id),
                    node_id: Some(node_id),
                    session_id: None,
                    attempt_no: Some(AttemptNo::FIRST),
                    trace_id: None,
                    payload: json!({}),
                },
                5,
            )
            .expect("ready");
        let token = LeaseToken::generate();
        store
            .lease_node(
                node_id,
                &token,
                "test-owner",
                hive_store::now_ms() + 60_000,
                6,
            )
            .expect("lease");
        let guard = LeaseGuard {
            attempt_no: AttemptNo::FIRST,
            lease_token: token,
        };
        store
            .transition_node_cas(
                node_id,
                &guard,
                NodeState::Running,
                &EventInput {
                    event_id: EventId::new(),
                    kind: EventKind::NodeStarted,
                    mission_id: mission.mission_id,
                    run_id: Some(run.run_id),
                    node_id: Some(node_id),
                    session_id: Some(old_session.session_id),
                    attempt_no: Some(AttemptNo::FIRST),
                    trace_id: None,
                    payload: json!({}),
                },
                7,
            )
            .expect("running");
        store
            .transition_node_cas(
                node_id,
                &guard,
                NodeState::NeedsRecovery,
                &EventInput {
                    event_id: EventId::new(),
                    kind: EventKind::NodeNeedsRecovery,
                    mission_id: mission.mission_id,
                    run_id: Some(run.run_id),
                    node_id: Some(node_id),
                    session_id: Some(old_session.session_id),
                    attempt_no: Some(AttemptNo::FIRST),
                    trace_id: None,
                    payload: json!({"reason": "test_restart"}),
                },
                8,
            )
            .expect("needs recovery");
        (mission.mission_id, node_id, old_session.session_id)
    };
    let transport = Arc::new(MockTransport::new(vec![streaming_completion()]).with_streaming());
    let store = Store::open(&db_path).expect("reopen");
    let (state, app) = app_for(&dir, store, catalog(), config(&dir), transport.clone());

    let retry = app
        .clone()
        .oneshot(post_json(&format!("/api/nodes/{node_id}/retry"), json!({})))
        .await
        .expect("retry");
    assert_eq!(retry.status(), StatusCode::OK);
    wait_mission(&state, mission_id, MissionState::Done).await;

    let store = state.store.lock().expect("store lock");
    let node = store.get_node(node_id).expect("node").expect("row");
    assert_eq!(node.state, NodeState::Succeeded);
    assert_eq!(node.attempt_no, AttemptNo::new(2).expect("attempt"));
    assert_eq!(
        store
            .get_agent_session(old_session_id)
            .expect("session")
            .expect("row")
            .state,
        AgentSessionState::Active
    );
    let succeeded = store
        .read_all_events()
        .expect("events")
        .into_iter()
        .find(|event| event.kind == EventKind::NodeSucceeded)
        .expect("node succeeded");
    assert_ne!(succeeded.session_id, Some(old_session_id));
    assert_eq!(transport.request_count(), 1);
}

struct ConcurrencyTransport {
    active: AtomicUsize,
    maximum: AtomicUsize,
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl ChatTransport for ConcurrencyTransport {
    fn send(&self, _request: &ChatRequest) -> Result<HttpResponse, LlmError> {
        Ok(HttpResponse::new(
            200,
            completion_body(&planner_plan(false).to_string(), 10),
        ))
    }

    fn supports_streaming(&self) -> bool {
        true
    }

    fn stream(
        &self,
        _request: &ChatRequest,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), LlmError>,
    ) -> Result<(), LlmError> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.maximum.fetch_max(active, Ordering::SeqCst);
        self.started.send(()).expect("started receiver");
        self.release
            .lock()
            .expect("release lock")
            .recv()
            .expect("release worker");
        sink(sse_completion().as_bytes())?;
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn global_node_semaphore_caps_parallelism_across_missions() {
    let dir = TempDir::new("global-cap");
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let transport = Arc::new(ConcurrencyTransport {
        active: AtomicUsize::new(0),
        maximum: AtomicUsize::new(0),
        started: started_tx,
        release: Mutex::new(release_rx),
    });
    let started = Arc::new(Mutex::new(started_rx));
    let mut runtime_config = config(&dir);
    runtime_config.global_max_parallel = 1;
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        catalog(),
        runtime_config,
        transport.clone(),
    );
    let first = create_mission(&app, "first mission").await;
    let second = create_mission(&app, "second mission").await;
    let first_id = MissionId::parse(first["mission"]["id"].as_str().expect("id")).expect("id");
    let second_id = MissionId::parse(second["mission"]["id"].as_str().expect("id")).expect("id");

    recv_started(&started).await;
    tokio::time::sleep(Duration::from_millis(75)).await;
    assert!(started.lock().expect("started lock").try_recv().is_err());
    for _ in 0..3 {
        release_tx.send(()).expect("release node");
        recv_started(&started).await;
    }
    release_tx.send(()).expect("release final node");
    wait_mission(&state, first_id, MissionState::Done).await;
    wait_mission(&state, second_id, MissionState::Done).await;
    assert_eq!(transport.maximum.load(Ordering::SeqCst), 1);
    assert_eq!(transport.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn retry_node_with_active_loop_returns_409_without_orphan_ready() {
    let dir = TempDir::new("retry-active");
    let db_path = dir.path().join("hive.db");
    let (mission_id, node_id, run_id) = {
        let mut store = Store::open(&db_path).expect("store");
        let mission = store
            .create_mission("retry-active", "blocked retry", 1)
            .expect("mission");
        let (_, run) = store
            .claim_mission_for_execution(mission.mission_id, 2)
            .expect("claim");
        let node_id = NodeId::new();
        store
            .install_mission_plan(
                mission.mission_id,
                run.run_id,
                &plan_input(&[node_id], false),
                3,
            )
            .expect("plan");
        (mission.mission_id, node_id, run.run_id)
    };

    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let transport = Arc::new(ConcurrencyTransport {
        active: AtomicUsize::new(0),
        maximum: AtomicUsize::new(0),
        started: started_tx,
        release: Mutex::new(release_rx),
    });
    let started = Arc::new(Mutex::new(started_rx));
    let store = Store::open(&db_path).expect("reopen");
    let (state, app) = app_for(&dir, store, catalog(), config(&dir), transport.clone());

    assert!(state.recover_missions().is_empty());
    recv_started(&started).await;

    {
        let mut store = state.store.lock().expect("store lock");
        let node = store.get_node(node_id).expect("node").expect("row");
        assert_eq!(node.state, NodeState::Running);
        store
            .transition_node_and_emit(
                node_id,
                NodeState::NeedsRecovery,
                &EventInput {
                    event_id: EventId::new(),
                    kind: EventKind::NodeNeedsRecovery,
                    mission_id,
                    run_id: Some(run_id),
                    node_id: Some(node_id),
                    session_id: None,
                    attempt_no: Some(AttemptNo::FIRST),
                    trace_id: None,
                    payload: json!({"reason": "test_lease_expired"}),
                },
                hive_store::now_ms(),
            )
            .expect("needs recovery");
    }

    let retry = app
        .clone()
        .oneshot(post_json(&format!("/api/nodes/{node_id}/retry"), json!({})))
        .await
        .expect("retry");
    assert_eq!(retry.status(), StatusCode::CONFLICT);
    let body = json_body(retry).await;
    assert_eq!(body["error"]["code"], "mission_already_active");

    {
        let store = state.store.lock().expect("store lock");
        let node = store.get_node(node_id).expect("node").expect("row");
        assert_eq!(
            node.state,
            NodeState::NeedsRecovery,
            "retry on an active mission must not leave an orphan ready node"
        );
    }

    release_tx.send(()).expect("release blocked worker");
    tokio::time::sleep(Duration::from_millis(200)).await;
}

#[tokio::test]
async fn planner_budget_overrun_fails_the_mission_without_installing_nodes() {
    let dir = TempDir::new("budget");
    let db_path = dir.path().join("hive.db");
    let mission_id = {
        let mut store = Store::open(&db_path).expect("store");
        let mission = store
            .create_mission("budget", "too expensive", 1)
            .expect("mission");
        store
            .append_event(&EventInput {
                event_id: EventId::new(),
                kind: EventKind::MissionCreated,
                mission_id: mission.mission_id,
                run_id: None,
                node_id: None,
                session_id: None,
                attempt_no: None,
                trace_id: None,
                payload: json!({"goal": "too expensive", "title": "budget"}),
            })
            .expect("mission created event");
        store
            .set_budget(
                "mission",
                &mission.mission_id.to_string(),
                BudgetDimension::Tokens,
                None,
                BudgetLimits {
                    hard_limit: Some(5),
                    soft_limit: None,
                },
                2,
            )
            .expect("budget");
        mission.mission_id
    };
    let transport = Arc::new(MockTransport::new(vec![completion(
        &planner_plan(false).to_string(),
        10,
    )]));
    let store = Store::open(&db_path).expect("reopen");
    let (state, app) = app_for(&dir, store, catalog(), config(&dir), transport.clone());

    let start = app
        .clone()
        .oneshot(post_json(
            &format!("/api/missions/{mission_id}/start"),
            json!({}),
        ))
        .await
        .expect("start");
    assert_eq!(start.status(), StatusCode::ACCEPTED);
    wait_mission(&state, mission_id, MissionState::Failed).await;
    let detail = detail(&app, mission_id).await;
    assert!(detail["nodes"].as_array().expect("nodes").is_empty());
    assert!(
        detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|event| event["kind"] == "mission.failed"),
        "{detail}"
    );
    let events = state
        .store
        .lock()
        .expect("store lock")
        .read_all_events()
        .expect("events");
    assert!(
        events.iter().any(|event| {
            event.kind == EventKind::MissionFailed && event.payload["reason"] == "budget_exceeded"
        }),
        "{events:?}"
    );
    assert_eq!(transport.request_count(), 1);
}

#[tokio::test]
async fn empty_model_catalog_fails_closed_before_transport_io() {
    let dir = TempDir::new("catalog");
    let transport = Arc::new(MockTransport::default());
    let (state, app) = app_for(
        &dir,
        Store::open(&dir.path().join("hive.db")).expect("store"),
        ModelCatalog::new(),
        config(&dir),
        transport.clone(),
    );
    let created = create_mission(&app, "must not call a model").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("id")).expect("id");
    wait_mission(&state, mission_id, MissionState::Failed).await;
    assert_eq!(transport.request_count(), 0);
}

#[tokio::test]
async fn planner_429_degrades_to_linear4_and_still_completes() {
    let dir = TempDir::new("degraded");
    let transport = Arc::new(MockTransport::new(vec![
        MockResponse::text(429, "rate limited"),
        completion("scout output", 8),
        completion("builder output", 8),
        completion("scribe output", 8),
        completion("critic output", 8),
    ]));
    let (state, app) = mock_app(&dir, transport, config(&dir));
    let created = create_mission(&app, "degrade safely").await;
    let mission_id = MissionId::parse(created["mission"]["id"].as_str().expect("id")).expect("id");
    wait_mission(&state, mission_id, MissionState::Done).await;
    let detail = detail(&app, mission_id).await;
    assert_eq!(detail["nodes"].as_array().expect("nodes").len(), 4);
    assert!(
        detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|event| event["kind"] == "plan.degraded"
                && event["payload"]["fallback"] == "linear4")
    );
}
