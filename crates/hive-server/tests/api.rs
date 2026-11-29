use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use hive_llm::{ModelCatalog, ModelEntry};
use hive_server::{build_router, AppState};
use hive_store::Store;
use hive_types::NodeId;
use hive_workspace::WorktreeManager;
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
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "hive-server-api-{name}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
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
        ..ModelEntry::default()
    }])
}

fn app_with_catalog(catalog: ModelCatalog) -> Router {
    let store = Store::open_in_memory().expect("store");
    let state = AppState::new(
        store,
        catalog,
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    build_router(state)
}

fn app() -> Router {
    app_with_catalog(catalog())
}

async fn json_body(response: axum::response::Response) -> Value {
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|_| {
        panic!(
            "expected JSON body, status {status}: {}",
            String::from_utf8_lossy(&bytes)
        )
    })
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

fn delete(uri: &str) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap()
}

fn app_with_token(token: &str) -> Router {
    let store = Store::open_in_memory().expect("store");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_token(Some(token.to_owned()));
    build_router(state)
}

fn authorized(mut request: Request<Body>, token: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::AUTHORIZATION,
        header::HeaderValue::from_str(&format!("Bearer {token}")).expect("authorization header"),
    );
    request
}

fn with_origin(mut request: Request<Body>, origin: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::ORIGIN,
        header::HeaderValue::from_str(origin).expect("origin header"),
    );
    request
}

fn preflight(uri: &str, origin: &str, request_method: &str) -> Request<Body> {
    Request::builder()
        .method("OPTIONS")
        .uri(uri)
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, request_method)
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization,content-type,last-event-id",
        )
        .body(Body::empty())
        .unwrap()
}

fn header_text(response: &axum::response::Response, name: header::HeaderName) -> String {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

fn assert_cors(response: &axum::response::Response, origin: &str) {
    assert_eq!(
        header_text(response, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        origin
    );
    assert_eq!(header_text(response, header::VARY), "Origin");
    assert_eq!(
        header_text(response, header::ACCESS_CONTROL_ALLOW_METHODS),
        "GET, POST, DELETE, OPTIONS"
    );
    assert_eq!(
        header_text(response, header::ACCESS_CONTROL_ALLOW_HEADERS),
        "Authorization, Content-Type, Last-Event-ID"
    );
    assert_eq!(header_text(response, header::ACCESS_CONTROL_MAX_AGE), "600");
    assert!(header_text(response, header::ACCESS_CONTROL_ALLOW_CREDENTIALS).is_empty());
}

#[tokio::test]
async fn health_reports_schema_version_without_secrets() {
    let response = app().oneshot(get("/api/health")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["schema_version"], hive_store::SCHEMA_VERSION);
    assert_eq!(body["event_schema_version"], 1);
    assert!(!body.to_string().contains("api"));
}

#[tokio::test]
async fn health_endpoints_add_status_checks_and_live_ready() {
    let app = app();
    let response = app.clone().oneshot(get("/api/health")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["status"], "ready");
    assert_eq!(body["checks"]["database"], "ok");
    assert!(body["retained_since_seq"].as_u64().is_some());
    assert!(body["budget"]["exceeded_total"].is_object());

    let live = app.clone().oneshot(get("/api/health/live")).await.unwrap();
    assert_eq!(live.status(), StatusCode::OK);
    assert_eq!(json_body(live).await["status"], "live");

    let ready = app.oneshot(get("/api/health/ready")).await.unwrap();
    assert_eq!(ready.status(), StatusCode::OK);
    assert_eq!(json_body(ready).await["status"], "ready");
}

#[tokio::test]
async fn ready_fails_without_model_catalog() {
    let app = app_with_catalog(ModelCatalog::new());
    let response = app.oneshot(get("/api/health/ready")).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn health_stays_200_but_degraded_with_pending_approval() {
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let store = Store::open_in_memory().expect("store");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    {
        let mut store = state.store.lock().unwrap();
        let mission = store.create_mission("m", "g", 0).expect("mission");
        let run = store.create_run(mission.mission_id, 0).expect("run");
        let node = store
            .add_node(mission.mission_id, run.run_id, 3, 0)
            .expect("node");
        store
            .create_approval(&ApprovalInput {
                mission_id: mission.mission_id,
                run_id: Some(run.run_id),
                node_id: node.node_id,
                session_id: None,
                tool_call_id: ToolCallId::new(),
                tool_name: "fs.write".to_owned(),
                tool_version: 1,
                request_hash: "deadbeef".to_owned(),
                arguments_preview: "{}".to_owned(),
                policy_version: "v1".to_owned(),
                attempt_no: AttemptNo::FIRST,
                lease_token: LeaseToken::generate(),
                expires_at_ms: hive_store::now_ms() + 60_000,
            })
            .expect("approval");
    }
    let app = build_router(state);
    let response = app.oneshot(get("/api/health")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["status"], "degraded");
    assert_eq!(body["checks"]["approvals"], "degraded");
}

#[tokio::test]
async fn archived_mission_forces_snapshot_for_old_cursors() {
    use hive_store::Store;
    use hive_types::{EventId, EventInput, EventKind, MissionState};

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    for kind in [EventKind::MissionCreated, EventKind::MissionCancelled] {
        store
            .append_event(&EventInput {
                event_id: EventId::new(),
                kind,
                mission_id: mission.mission_id,
                run_id: None,
                node_id: None,
                session_id: None,
                attempt_no: None,
                trace_id: None,
                payload: json!({}),
            })
            .expect("event");
    }
    store
        .transition_mission(mission.mission_id, MissionState::Cancelled, 2)
        .expect("terminal");

    let archive_dir =
        std::env::temp_dir().join(format!("hive-server-archive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&archive_dir);
    std::fs::create_dir_all(&archive_dir).expect("archive dir");
    let report = store
        .archive_mission(&archive_dir, mission.mission_id, 3)
        .expect("archive");
    assert_eq!(report.retained_since_seq, 3);

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);
    for after_seq in [0, 2] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/events?after_seq={after_seq}"))
                    .header(header::ACCEPT, "text/event-stream")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::CONFLICT,
            "after_seq {after_seq}"
        );
        let body = json_body(response).await;
        assert_eq!(body["snapshot_required"], true);
        assert_eq!(body["retained_since_seq"], 3);
        assert_eq!(body["after_seq"], after_seq);
    }

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/events?after_seq=3")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let _ = std::fs::remove_dir_all(&archive_dir);
}

#[tokio::test]
async fn retained_floor_survives_server_restart() {
    use hive_store::Store;
    use hive_types::{EventId, EventInput, EventKind, MissionState};

    let dir = TempDir::new("retention-restart");
    let db = dir.path().join("hive.db");
    {
        let mut store = Store::open(&db).expect("open store");
        let mission = store.create_mission("m", "g", 0).expect("mission");
        for kind in [EventKind::MissionCreated, EventKind::MissionCancelled] {
            store
                .append_event(&EventInput {
                    event_id: EventId::new(),
                    kind,
                    mission_id: mission.mission_id,
                    run_id: None,
                    node_id: None,
                    session_id: None,
                    attempt_no: None,
                    trace_id: None,
                    payload: json!({}),
                })
                .expect("event");
        }
        store
            .transition_mission(mission.mission_id, MissionState::Cancelled, 2)
            .expect("terminal");
        let report = store
            .archive_mission(&dir.path().join("archive"), mission.mission_id, 3)
            .expect("archive");
        assert_eq!(report.retained_since_seq, 3);
    }

    let store = Store::open(&db).expect("reopen store");
    assert_eq!(store.retained_since_seq().expect("floor"), 3);
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events?after_seq=0")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = json_body(response).await;
    assert_eq!(body["snapshot_required"], true);
    assert_eq!(body["retained_since_seq"], 3);

    let health = app.oneshot(get("/api/health")).await.unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(json_body(health).await["retained_since_seq"], 3);
}

#[tokio::test]
async fn create_mission_validates_goal_and_json() {
    let empty = post_json("/api/missions", json!({ "goal": "   " }));
    let response = app().oneshot(empty).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "invalid_request"
    );

    let bad = Request::builder()
        .method("POST")
        .uri("/api/missions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{not json"))
        .unwrap();
    let response = app().oneshot(bad).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let created = post_json("/api/missions", json!({ "goal": "ship it" }));
    let response = app().oneshot(created).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = json_body(response).await;
    assert_eq!(body["mission"]["state"], "queued");
    assert!(body["last_seq"].as_u64().unwrap() >= 1);
}

#[tokio::test]
async fn events_rejects_invalid_cursor_and_sequence_ahead() {
    let app = app();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events?after_seq=-1")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "invalid_seq");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events?after_seq=999")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(response).await["error"]["code"], "sequence_ahead");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events?after_seq=2")
                .header(header::ACCEPT, "text/event-stream")
                .header("last-event-id", "3")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "invalid_cursor");
}

#[tokio::test]
async fn events_requires_event_stream_accept() {
    let response = app().oneshot(get("/api/events")).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "unsupported_media_type"
    );
}

#[tokio::test]
async fn write_body_over_64kib_returns_413() {
    let body = vec![b' '; 65 * 1024];
    let response = app()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/missions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "payload_too_large"
    );
}

#[tokio::test]
async fn malicious_origin_is_rejected() {
    for path in ["/api/state", "/api/events", "/api/missions"] {
        let request = Request::builder()
            .uri(path)
            .header(header::ORIGIN, "https://evil.example")
            .header(header::ACCEPT, "text/event-stream")
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "path {path}");
        assert_eq!(
            json_body(response).await["error"]["code"],
            "origin_forbidden"
        );
    }
}

#[tokio::test]
async fn tauri_origins_are_allowed() {
    for origin in [
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
        "http://127.0.0.1:8765",
        "http://localhost:8765",
    ] {
        let request = Request::builder()
            .uri("/api/health")
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "origin {origin}");
    }
}

#[tokio::test]
async fn cors_preflight_for_allowed_origins_is_204_without_token() {
    let app = app_with_token("cors-token");
    for origin in ["tauri://localhost", "http://tauri.localhost"] {
        for (uri, method) in [
            ("/api/state", "GET"),
            ("/api/missions", "POST"),
            ("/api/routines/example", "DELETE"),
        ] {
            let response = app
                .clone()
                .oneshot(preflight(uri, origin, method))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NO_CONTENT, "{origin} {uri}");
            assert_cors(&response, origin);
        }
    }
}

#[tokio::test]
async fn cors_preflight_rejects_unknown_origin() {
    let response = app()
        .oneshot(preflight("/api/state", "https://evil.example", "GET"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "origin_forbidden"
    );
}

#[tokio::test]
async fn token_get_and_post_with_tauri_origin_include_cors() {
    let token = "cors-token";
    let origin = "http://tauri.localhost";
    let app = app_with_token(token);

    let get_response = app
        .clone()
        .oneshot(with_origin(authorized(get("/api/state"), token), origin))
        .await
        .unwrap();
    assert_eq!(get_response.status(), StatusCode::OK);
    assert_cors(&get_response, origin);

    let post_response = app
        .oneshot(with_origin(
            authorized(post_json("/api/missions", json!({"goal": "cors"})), token),
            origin,
        ))
        .await
        .unwrap();
    assert_eq!(post_response.status(), StatusCode::CREATED);
    assert_cors(&post_response, origin);
}

#[tokio::test]
async fn unauthorized_response_keeps_cors_headers() {
    let origin = "tauri://localhost";
    let response = app_with_token("cors-token")
        .oneshot(with_origin(get("/api/state"), origin))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_cors(&response, origin);
}

#[tokio::test]
async fn sse_response_includes_cors_headers() {
    let origin = "tauri://localhost";
    let request = Request::builder()
        .uri("/api/events?after_seq=0")
        .header(header::ACCEPT, "text/event-stream")
        .body(Body::empty())
        .unwrap();
    let response = app().oneshot(with_origin(request, origin)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_text(&response, header::CONTENT_TYPE).starts_with("text/event-stream"));
    assert_cors(&response, origin);
}

#[tokio::test]
async fn bearer_token_is_required_for_api_and_never_echoed() {
    let token = "desktop-test-token";
    let app = app_with_token(token);

    let missing = app.clone().oneshot(get("/api/state")).await.unwrap();
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(missing).await["error"]["code"], "unauthorized");

    let wrong = app
        .clone()
        .oneshot(authorized(get("/api/state"), "wrong-token"))
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

    let allowed = app
        .clone()
        .oneshot(authorized(get("/api/state"), token))
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
    let body = json_body(allowed).await;
    assert_eq!(body["config"]["authentication_required"], true);
    assert!(!body.to_string().contains(token));

    let health = app
        .oneshot(authorized(get("/api/health"), token))
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    let body = json_body(health).await;
    assert_eq!(body["authentication_required"], true);
    assert!(!body.to_string().contains(token));
}

#[tokio::test]
async fn health_probes_are_exempt_but_summary_requires_token() {
    let app = app_with_token("probe-token");

    let summary = app.clone().oneshot(get("/api/health")).await.unwrap();
    assert_eq!(summary.status(), StatusCode::UNAUTHORIZED);

    for path in ["/api/health/live", "/api/health/ready"] {
        let response = app.clone().oneshot(get(path)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "path {path}");
    }
}

#[tokio::test]
async fn write_endpoints_never_bypass_token() {
    let app = app_with_token("write-token");
    let body = json!({ "goal": "do the thing" });

    let missing = app
        .clone()
        .oneshot(post_json("/api/missions", body.clone()))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);

    let wrong = app
        .clone()
        .oneshot(authorized(
            post_json("/api/missions", body.clone()),
            "wrong-token",
        ))
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

    let created = app
        .oneshot(authorized(post_json("/api/missions", body), "write-token"))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn unconfigured_token_keeps_existing_local_behavior() {
    let response = app().oneshot(get("/api/state")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["config"]["authentication_required"], false);
}

#[tokio::test]
async fn unknown_query_parameter_is_rejected() {
    let response = app().oneshot(get("/api/missions?foo=1")).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "unknown_parameter"
    );
}

#[tokio::test]
async fn concurrent_approval_decisions_have_single_winner() {
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let store = Store::open_in_memory().expect("store");
    let state = AppState::new(
        store,
        ModelCatalog::new(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let approval_id;
    {
        let mut store = state.store.lock().unwrap();
        let m = store.create_mission("m", "g", 0).expect("mission");
        let r = store.create_run(m.mission_id, 0).expect("run");
        let n = store.add_node(m.mission_id, r.run_id, 3, 0).expect("node");
        let approval = store
            .create_approval(&ApprovalInput {
                mission_id: m.mission_id,
                run_id: Some(r.run_id),
                node_id: n.node_id,
                session_id: None,
                tool_call_id: ToolCallId::new(),
                tool_name: "fs.write".to_owned(),
                tool_version: 1,
                request_hash: "deadbeef".to_owned(),
                arguments_preview: "{}".to_owned(),
                policy_version: "v1".to_owned(),
                attempt_no: AttemptNo::FIRST,
                lease_token: LeaseToken::generate(),
                expires_at_ms: hive_store::now_ms() + 60_000,
            })
            .expect("approval");
        approval_id = approval.approval_id;
    }

    let app = build_router(state);
    let mut handles = Vec::new();
    for _ in 0..10 {
        let app = app.clone();
        let approval_id = approval_id.to_string();
        handles.push(tokio::spawn(async move {
            let response = app
                .oneshot(post_json(
                    &format!("/api/approvals/{approval_id}"),
                    json!({ "decision": "approve" }),
                ))
                .await
                .unwrap();
            (response.status(), json_body(response).await)
        }));
    }
    let mut winners = 0;
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            winners += 1;
        } else {
            let code = body["error"]["code"].as_str().unwrap_or("");
            assert!(code == "approval_not_pending" || code == "approval_conflict");
        }
    }
    assert_eq!(winners, 1);
}

#[tokio::test]
async fn create_routine_validates_schedule_and_timezone() {
    for schedule in ["", "every:1m", "every:8d", "daily:24:00", "garbage"] {
        let response = app()
            .oneshot(post_json(
                "/api/routines",
                json!({ "name": "n", "goal": "g", "schedule": schedule }),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "schedule {schedule}"
        );
        assert_eq!(
            json_body(response).await["error"]["code"],
            "invalid_schedule",
            "schedule {schedule}"
        );
    }

    let response = app()
        .oneshot(post_json(
            "/api/routines",
            json!({ "name": "n", "goal": "g", "schedule": "every:5m", "timezone": "UTC" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "invalid_timezone"
    );
}

#[tokio::test]
async fn create_routine_returns_created_fields() {
    let response = app()
        .oneshot(post_json(
            "/api/routines",
            json!({ "name": "n", "goal": "g", "schedule": "hourly" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = json_body(response).await;
    assert!(body["routine"]["routine_id"]
        .as_str()
        .unwrap()
        .starts_with("rt_"));
    assert_eq!(body["routine"]["schedule"], "hourly");
    assert_eq!(body["routine"]["enabled"], true);
    assert_eq!(body["routine"]["timezone"], "Asia/Shanghai");
    assert!(body["routine"]["next_run_ms"].as_i64().unwrap() > 0);
}

#[tokio::test]
async fn create_routine_enforces_limit_of_fifty() {
    let app = app();
    for _ in 0..50 {
        let response = app
            .clone()
            .oneshot(post_json(
                "/api/routines",
                json!({ "name": "n", "goal": "g", "schedule": "every:5m" }),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let response = app
        .oneshot(post_json(
            "/api/routines",
            json!({ "name": "n", "goal": "g", "schedule": "every:5m" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "routine_limit");
}

#[tokio::test]
async fn list_update_and_delete_routine() {
    let app = app();
    let created = app
        .clone()
        .oneshot(post_json(
            "/api/routines",
            json!({ "name": "n", "goal": "g", "schedule": "every:5m" }),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let routine_id = json_body(created).await["routine"]["routine_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let listed = app.clone().oneshot(get("/api/routines")).await.unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let body = json_body(listed).await;
    assert_eq!(body["routines"].as_array().unwrap().len(), 1);

    let updated = app
        .clone()
        .oneshot(post_json(
            &format!("/api/routines/{routine_id}"),
            json!({ "enabled": false }),
        ))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json_body(updated).await["routine"]["enabled"], false);

    let deleted = app
        .clone()
        .oneshot(delete(&format!("/api/routines/{routine_id}")))
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(json_body(deleted).await["deleted"], routine_id);

    let listed = app.oneshot(get("/api/routines")).await.unwrap();
    assert_eq!(
        json_body(listed).await["routines"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn models_returns_public_capabilities_without_secrets() {
    let catalog = ModelCatalog::from_entries(vec![ModelEntry {
        id: "mock-model".to_owned(),
        display_name: Some("Mock".to_owned()),
        owned_by: Some("vendor".to_owned()),
        tool_call: Some(true),
        reasoning: Some(true),
        context_length: Some(128_000),
        max_output_tokens: Some(32_000),
        reasoning_levels: vec!["low".to_owned(), "high".to_owned()],
        supported_parameters: vec!["temperature".to_owned()],
        pricing: Some(json!({"input": 0.1, "output": 0.4, "currency": "USD"})),
        kind: Some("chat".to_owned()),
        native_endpoints: Some(json!(["chat"])),
        modalities: Some(json!(["text"])),
        ..ModelEntry::default()
    }]);
    let app = app_with_catalog(catalog);
    let response = app.oneshot(get("/api/models")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let models = body["models"].as_array().unwrap();
    assert_eq!(models.len(), 1);
    let model = &models[0];
    assert_eq!(model["id"], "mock-model");
    assert_eq!(model["display_name"], "Mock");
    assert_eq!(model["owned_by"], "vendor");
    assert_eq!(model["tool_call"], true);
    assert_eq!(model["reasoning"], true);
    assert_eq!(model["context_length"], 128_000);
    assert_eq!(model["max_output_tokens"], 32_000);
    assert_eq!(model["pricing"]["currency"], "USD");
    assert!(model.get("native_endpoints").is_none());
    assert!(model.get("modalities").is_none());
    assert_eq!(body["count"], 1);
    assert!(body["generated_at_ms"].as_i64().unwrap() > 0);
    let text = body.to_string();
    for banned in ["api_key", "base_url", "Authorization"] {
        assert!(!text.contains(banned), "leaked {banned}");
    }
}

#[tokio::test]
async fn transcript_replays_merges_paginates_and_redacts_tool_content() {
    use hive_store::{AgentMessageKind, AgentMessageRole, NewAgentMessage, NewAgentSession};
    use hive_types::{AttemptNo, EventId, EventInput, EventKind, ToolCallId};

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let session = store
        .create_agent_session(&NewAgentSession {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            role: "worker",
            model: "auto/auto",
            system_prompt: "",
            now_ms: 1,
        })
        .expect("session");
    let turn = store
        .start_turn(
            session.session_id,
            node.node_id,
            AttemptNo::FIRST,
            1,
            "auto/auto",
            2,
        )
        .expect("turn");

    store
        .append_event(&EventInput {
            event_id: EventId::new(),
            kind: EventKind::MessageUser,
            mission_id: mission.mission_id,
            run_id: None,
            node_id: None,
            session_id: None,
            attempt_no: None,
            trace_id: None,
            payload: json!({ "content": "hello" }),
        })
        .expect("user event");
    let tool_call_id = ToolCallId::new();
    store
        .insert_agent_message(&NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 0,
            kind: AgentMessageKind::Text,
            role: AgentMessageRole::Assistant,
            content: Some("the full answer"),
            arguments: None,
            tool_call_id: None,
            tool_name: None,
            now_ms: 10,
        })
        .expect("assistant");
    store
        .insert_agent_message(&NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 1,
            kind: AgentMessageKind::ToolCall,
            role: AgentMessageRole::Assistant,
            content: None,
            arguments: Some("{\"api_key\":\"abc123\"}"),
            tool_call_id: Some(tool_call_id),
            tool_name: Some("fs.read"),
            now_ms: 11,
        })
        .expect("tool call");
    let tool_output = "x".repeat(600) + " token=SUPERSECRET";
    store
        .insert_agent_message(&NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 2,
            kind: AgentMessageKind::Text,
            role: AgentMessageRole::Tool,
            content: Some(&tool_output),
            arguments: None,
            tool_call_id: Some(ToolCallId::new()),
            tool_name: Some("fs.read"),
            now_ms: 12,
        })
        .expect("tool result");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);
    let uri = format!(
        "/api/missions/{}/transcript?turn_limit=50",
        mission.mission_id
    );
    let response = app.oneshot(get(&uri)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["mission_id"], mission.mission_id.to_string());
    assert_eq!(body["schema_version"], 1);
    assert!(body["last_seq"].as_u64().is_some());
    assert_eq!(body["user_messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["user_messages"][0]["content"], "hello");
    let turns = body["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 1);
    let turn = &turns[0];
    assert_eq!(turn["model"], "auto/auto");
    assert_eq!(turn["messages"].as_array().unwrap().len(), 3);
    let messages = turn["messages"].as_array().unwrap();
    assert_eq!(messages[0]["kind"], "text");
    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "the full answer");
    assert_eq!(messages[1]["kind"], "tool_call");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["tool_name"], "fs.read");
    let arguments = messages[1]["arguments"].as_str().unwrap();
    assert!(arguments.contains("<redacted>"));
    assert!(!arguments.contains("abc123"));
    assert_eq!(messages[2]["kind"], "text");
    assert_eq!(messages[2]["role"], "tool");
    let tool_content = messages[2]["content"].as_str().unwrap();
    assert_eq!(tool_content.chars().count(), 512);
    assert!(!tool_content.contains("SUPERSECRET"));
    assert_eq!(body["has_more"], false);
    assert!(body["next_turn_offset"].is_null());
}

#[tokio::test]
async fn transcript_paginates_with_turn_offset() {
    use hive_store::{AgentMessageKind, AgentMessageRole, NewAgentMessage, NewAgentSession};
    use hive_types::AttemptNo;

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let session = store
        .create_agent_session(&NewAgentSession {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            role: "worker",
            model: "auto/auto",
            system_prompt: "",
            now_ms: 1,
        })
        .expect("session");
    let turn = store
        .start_turn(
            session.session_id,
            node.node_id,
            AttemptNo::FIRST,
            1,
            "auto/auto",
            2,
        )
        .expect("turn1");
    let turn2 = store
        .start_turn(
            session.session_id,
            node.node_id,
            AttemptNo::FIRST,
            2,
            "auto/auto",
            3,
        )
        .expect("turn2");
    store
        .insert_agent_message(&NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 0,
            kind: AgentMessageKind::Text,
            role: AgentMessageRole::Assistant,
            content: Some("a0"),
            arguments: None,
            tool_call_id: None,
            tool_name: None,
            now_ms: 10,
        })
        .expect("a0");
    store
        .insert_agent_message(&NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn2.turn_id,
            ordinal: 0,
            kind: AgentMessageKind::Text,
            role: AgentMessageRole::Assistant,
            content: Some("a1"),
            arguments: None,
            tool_call_id: None,
            tool_name: None,
            now_ms: 20,
        })
        .expect("a1");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let uri = format!(
        "/api/missions/{}/transcript?turn_limit=1",
        mission.mission_id
    );
    let first = app.clone().oneshot(get(&uri)).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let first_body = json_body(first).await;
    assert_eq!(first_body["turns"].as_array().unwrap().len(), 1);
    assert_eq!(first_body["turns"][0]["messages"][0]["content"], "a0");
    assert_eq!(first_body["has_more"], true);
    assert_eq!(first_body["next_turn_offset"], 1);

    let second_uri = format!(
        "/api/missions/{}/transcript?turn_limit=1&turn_offset={}",
        mission.mission_id, 1
    );
    let second = app.oneshot(get(&second_uri)).await.unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let second_body = json_body(second).await;
    assert_eq!(second_body["turns"].as_array().unwrap().len(), 1);
    assert_eq!(second_body["turns"][0]["messages"][0]["content"], "a1");
    assert_eq!(second_body["has_more"], false);
}

#[tokio::test]
async fn control_plane_rejects_invalid_transitions_with_409() {
    use hive_types::MissionState;

    let mut store = Store::open_in_memory().expect("store");
    let queued = store.create_mission("queued", "g", 0).expect("mission");
    let terminal = store.create_mission("terminal", "g", 0).expect("mission");
    store
        .transition_mission(terminal.mission_id, MissionState::Cancelled, 1)
        .expect("terminal");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    for (action, id) in [
        ("pause", queued.mission_id),
        ("resume", queued.mission_id),
        ("cancel", terminal.mission_id),
    ] {
        let uri = format!("/api/missions/{id}/{action}");
        let response = app
            .clone()
            .oneshot(post_json(&uri, json!({})))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT, "{action}");
        let body = json_body(response).await;
        assert_eq!(body["error"]["code"], "conflict", "{action}");
    }
}

#[tokio::test]
async fn pause_and_resume_persist_mission_events() {
    use hive_types::MissionState;

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    store
        .transition_mission(mission.mission_id, MissionState::Planning, 1)
        .expect("planning");
    store
        .transition_mission(mission.mission_id, MissionState::Running, 2)
        .expect("running");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let pause_uri = format!("/api/missions/{}/pause", mission.mission_id);
    let response = app
        .clone()
        .oneshot(post_json(&pause_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["mission"]["state"], "paused");

    let resume_uri = format!("/api/missions/{}/resume", mission.mission_id);
    let response = app
        .clone()
        .oneshot(post_json(&resume_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["mission"]["state"], "running");

    let detail = app
        .oneshot(get(&format!("/api/missions/{}", mission.mission_id)))
        .await
        .unwrap();
    let detail_body = json_body(detail).await;
    let kinds: Vec<&str> = detail_body["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"mission.paused"), "{kinds:?}");
    assert!(kinds.contains(&"mission.resumed"), "{kinds:?}");
}

#[tokio::test]
async fn control_plane_rejects_repeat_operations_with_409() {
    use hive_types::MissionState;

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    store
        .transition_mission(mission.mission_id, MissionState::Planning, 1)
        .expect("planning");
    store
        .transition_mission(mission.mission_id, MissionState::Running, 2)
        .expect("running");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let pause_uri = format!("/api/missions/{}/pause", mission.mission_id);
    let first_pause = app
        .clone()
        .oneshot(post_json(&pause_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(first_pause.status(), StatusCode::OK);

    let second_pause = app
        .clone()
        .oneshot(post_json(&pause_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(second_pause.status(), StatusCode::CONFLICT);
    let body = json_body(second_pause).await;
    assert_eq!(body["error"]["code"], "conflict");

    let resume_uri = format!("/api/missions/{}/resume", mission.mission_id);
    let first_resume = app
        .clone()
        .oneshot(post_json(&resume_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(first_resume.status(), StatusCode::OK);

    let second_resume = app
        .oneshot(post_json(&resume_uri, json!({})))
        .await
        .unwrap();
    assert_eq!(second_resume.status(), StatusCode::CONFLICT);
    let body = json_body(second_resume).await;
    assert_eq!(body["error"]["code"], "conflict");
}

#[tokio::test]
async fn cancel_cascades_nodes_and_pending_approvals() {
    use hive_store::{ApprovalInput, NewAgentSession};
    use hive_types::{AttemptNo, LeaseToken, MissionState, ToolCallId};

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    store
        .transition_mission(mission.mission_id, MissionState::Planning, 1)
        .expect("planning");
    store
        .transition_mission(mission.mission_id, MissionState::Running, 2)
        .expect("running");
    let run = store.create_run(mission.mission_id, 1).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 1)
        .expect("node");
    let session = store
        .create_agent_session(&NewAgentSession {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            role: "worker",
            model: "auto/auto",
            system_prompt: "",
            now_ms: 1,
        })
        .expect("session");
    let turn = store
        .start_turn(
            session.session_id,
            node.node_id,
            AttemptNo::FIRST,
            1,
            "auto/auto",
            2,
        )
        .expect("turn");
    let tool_call_id = ToolCallId::new();
    store
        .insert_agent_message(&hive_store::NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 0,
            kind: hive_store::AgentMessageKind::ToolCall,
            role: hive_store::AgentMessageRole::Assistant,
            content: None,
            arguments: Some("{\"path\":\"/tmp/x\"}"),
            tool_call_id: Some(tool_call_id),
            tool_name: Some("fs.write"),
            now_ms: 3,
        })
        .expect("tool call");
    store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: Some(session.session_id),
            tool_call_id,
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "deadbeef".to_owned(),
            arguments_preview: "{}".to_owned(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("approval");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let uri = format!("/api/missions/{}/cancel", mission.mission_id);
    let response = app
        .clone()
        .oneshot(post_json(&uri, json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["mission"]["state"], "cancelled");

    let detail = app
        .oneshot(get(&format!("/api/missions/{}", mission.mission_id)))
        .await
        .unwrap();
    let detail_body = json_body(detail).await;
    assert_eq!(detail_body["mission"]["state"], "cancelled");
    assert_eq!(detail_body["nodes"][0]["state"], "cancelled");
    assert_eq!(detail_body["approvals"][0]["state"], "cancelled");
}

#[tokio::test]
async fn approval_get_returns_desensitized_arguments_and_null_diff() {
    use hive_store::{ApprovalInput, NewAgentSession};
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let session = store
        .create_agent_session(&NewAgentSession {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            role: "worker",
            model: "auto/auto",
            system_prompt: "",
            now_ms: 1,
        })
        .expect("session");
    let turn = store
        .start_turn(
            session.session_id,
            node.node_id,
            AttemptNo::FIRST,
            1,
            "auto/auto",
            2,
        )
        .expect("turn");
    let tool_call_id = ToolCallId::new();
    store
        .insert_agent_message(&hive_store::NewAgentMessage {
            mission_id: mission.mission_id,
            turn_id: turn.turn_id,
            ordinal: 0,
            kind: hive_store::AgentMessageKind::ToolCall,
            role: hive_store::AgentMessageRole::Assistant,
            content: None,
            arguments: Some("{\"api_key\":\"supersecret123\"}"),
            tool_call_id: Some(tool_call_id),
            tool_name: Some("fs.write"),
            now_ms: 3,
        })
        .expect("tool call");
    let approval = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: Some(session.session_id),
            tool_call_id,
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "deadbeef".to_owned(),
            arguments_preview: "{}".to_owned(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("approval");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let response = app
        .oneshot(get(&format!("/api/approvals/{}", approval.approval_id)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["id"], approval.approval_id.to_string());
    assert_eq!(body["diff"], Value::Null);
    let arguments = body["arguments"].to_string();
    assert!(arguments.contains("<redacted>"), "{arguments}");
    assert!(!arguments.contains("supersecret123"), "{arguments}");
}

#[tokio::test]
async fn stream_endpoint_requires_mission_and_returns_sse() {
    use hive_types::MissionId;

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    );
    let app = build_router(state);

    let missing = app
        .clone()
        .oneshot(get(&format!("/api/missions/{}/stream", MissionId::new())))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let response = app
        .oneshot(get(&format!("/api/missions/{}/stream", mission.mission_id)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(content_type, "text/event-stream; charset=utf-8");
}

fn git(repo: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-q"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "user.name", "Test"]);
    std::fs::write(dir.join("README.md"), b"base\n").expect("write");
    std::fs::write(dir.join(".gitignore"), b"/.hive/\n").expect("gitignore");
    git(dir, &["add", "README.md", ".gitignore"]);
    git(dir, &["commit", "-q", "-m", "init"]);
}

fn head_sha(repo: &Path) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn worktree_app(root: &Path) -> Router {
    let store = Store::open_in_memory().expect("store");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(root.to_path_buf());
    build_router(state)
}

fn worktree_state_with_node(root: &Path, node_id: NodeId) -> (AppState, Router) {
    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    store
        .add_node_with_id(node_id, mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(root.to_path_buf());
    let app = build_router(state.clone());
    (state, app)
}

fn worktree_app_with_node(root: &Path, node_id: NodeId) -> Router {
    worktree_state_with_node(root, node_id).1
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[tokio::test]
async fn worktrees_list_reports_registered_worktree() {
    let dir = TempDir::new("worktree-list");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    let app = worktree_app(dir.path());

    let response = app.oneshot(get("/api/worktrees")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let items = body["worktrees"].as_array().expect("array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], node.prefixed());
    assert_eq!(
        items[0]["path"].as_str().unwrap().replace('\\', "/"),
        handle.path.display().to_string().replace('\\', "/")
    );
    assert_eq!(items[0]["branch"], handle.branch);
    assert_eq!(items[0]["status"], "clean");
    assert_eq!(items[0]["dirty"], false);
    assert_eq!(items[0]["base_revision"], head_sha(dir.path()));
}

#[tokio::test]
async fn worktree_status_reports_git_status_summary() {
    let dir = TempDir::new("worktree-status");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("README.md"), b"modified\n").expect("modify");
    std::fs::write(handle.path.join("staged.txt"), b"staged").expect("staged");
    git(&handle.path, &["add", "staged.txt"]);
    std::fs::write(handle.path.join("untracked.txt"), b"untracked").expect("untracked");
    let app = worktree_app(dir.path());

    let response = app
        .oneshot(get(&format!("/api/worktrees/{}/status", node.prefixed())))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["branch"], handle.branch);
    assert_eq!(body["unstaged"], json!(["README.md"]));
    assert_eq!(body["staged"], json!(["staged.txt"]));
    assert_eq!(body["untracked"], json!(["untracked.txt"]));
}

#[tokio::test]
async fn worktree_diff_reports_patch_and_rejects_escapes() {
    let dir = TempDir::new("worktree-diff");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("README.md"), b"base\nhive\n").expect("modify");
    git(&handle.path, &["add", "README.md"]);
    git(&handle.path, &["commit", "-q", "-m", "add hive"]);
    let app = worktree_app(dir.path());

    let response = app
        .clone()
        .oneshot(get(&format!("/api/worktrees/{}/diff", node.prefixed())))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert!(body["patch"].as_str().unwrap().contains("+hive"));
    assert_eq!(body["stats"]["additions"], 1);
    assert_eq!(body["stats"]["deletions"], 0);

    let response = app
        .clone()
        .oneshot(get(&format!(
            "/api/worktrees/{}/diff?path=../outside",
            node.prefixed()
        )))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "path_out_of_scope"
    );

    let target = dir.path().join("evil.txt");
    let injected = format!("--output={}", target.display());
    let response = app
        .clone()
        .oneshot(get(&format!(
            "/api/worktrees/{}/diff?base={}",
            node.prefixed(),
            url_encode(&injected)
        )))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "invalid_base");
    assert!(!target.exists(), "option injection must not write a file");

    let response = app
        .clone()
        .oneshot(get(&format!(
            "/api/worktrees/{}/diff?base=not-a-revision",
            node.prefixed()
        )))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "invalid_base");
}

#[tokio::test]
async fn worktree_diff_truncates_large_patches() {
    let dir = TempDir::new("worktree-truncate");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("big.txt"), "x".repeat(100 * 1024)).expect("write");
    git(&handle.path, &["add", "big.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "big"]);
    let app = worktree_app(dir.path());

    let response = app
        .oneshot(get(&format!("/api/worktrees/{}/diff", node.prefixed())))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["truncated"], true);
    assert!(body["patch"].as_str().unwrap().len() <= 64 * 1024);
    assert_eq!(body["stats"]["additions"], 1);
}

#[tokio::test]
async fn merge_creates_approval_does_not_write_and_injects_diff() {
    let dir = TempDir::new("worktree-merge");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("feature.txt"), b"feature\n").expect("write");
    git(&handle.path, &["add", "feature.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "feature"]);
    let base_head = head_sha(dir.path());
    let app = worktree_app_with_node(dir.path(), node);

    let uri = format!("/api/worktrees/{}/merge", node.prefixed());
    let response = app
        .clone()
        .oneshot(post_json(&uri, json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = json_body(response).await;
    assert_eq!(body["approval"]["tool_name"], "git.merge");
    assert_eq!(body["approval"]["state"], "pending");
    let approval_id = body["approval"]["id"].as_str().unwrap().to_owned();

    assert_eq!(head_sha(dir.path()), base_head);
    assert!(!dir.path().join("feature.txt").exists());

    let response = app
        .clone()
        .oneshot(get(&format!("/api/approvals/{approval_id}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert!(body["diff"]["patch"]
        .as_str()
        .unwrap_or_default()
        .contains("+feature"));
    assert_eq!(body["diff"]["stats"]["additions"], 1);

    let response = app
        .clone()
        .oneshot(post_json(&uri, json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "merge_already_pending"
    );
}

#[tokio::test]
async fn approval_diff_is_null_for_non_diffable_and_synthetic_for_fs_write() {
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let dir = TempDir::new("approval-diff");
    init_repo(dir.path());
    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let write = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "hash-write".to_owned(),
            arguments_preview: json!({"path": "out.txt", "content": "hello\nhive\n"}).to_string(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("write approval");
    let shell = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "shell.run".to_owned(),
            tool_version: 1,
            request_hash: "hash-shell".to_owned(),
            arguments_preview: json!({"program": "cmd.exe"}).to_string(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("shell approval");
    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(dir.path().to_path_buf());
    let app = build_router(state);

    let response = app
        .clone()
        .oneshot(get(&format!("/api/approvals/{}", write.approval_id)))
        .await
        .unwrap();
    let body = json_body(response).await;
    assert_eq!(body["diff"]["path"], "out.txt");
    assert_eq!(body["diff"]["stats"]["additions"], 2);
    assert!(body["diff"]["patch"].as_str().unwrap().contains("+hive"));

    let response = app
        .clone()
        .oneshot(get(&format!("/api/approvals/{}", shell.approval_id)))
        .await
        .unwrap();
    assert_eq!(json_body(response).await["diff"], Value::Null);
}

#[tokio::test]
async fn approving_merge_executes_and_audits_tool_lifecycle() {
    let dir = TempDir::new("worktree-approve-merge");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("feature.txt"), b"feature\n").expect("write");
    git(&handle.path, &["add", "feature.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "feature"]);
    let base_head = head_sha(dir.path());
    let app = worktree_app_with_node(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let approval_body = json_body(response).await;
    let approval_id = approval_body["approval"]["id"].as_str().unwrap().to_owned();
    let mission_id = approval_body["approval"]["mission_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tool_call_id = approval_body["approval"]["tool_call_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["approval"]["state"], "approved");
    assert_eq!(body["merge"]["status"], "merged");
    assert_ne!(head_sha(dir.path()), base_head);
    let merged = std::fs::read_to_string(dir.path().join("feature.txt")).expect("merged file");
    assert!(
        merged.contains("feature"),
        "unexpected merged file: {merged:?}"
    );

    let response = app
        .oneshot(get(&format!("/api/missions/{mission_id}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let events = body["events"].as_array().expect("events");
    let has_kind = |kind: &str| {
        events.iter().any(|event| {
            event["kind"] == kind
                && event["payload"]["tool_call_id"].as_str() == Some(tool_call_id.as_str())
        })
    };
    assert!(
        has_kind("node.tool_call"),
        "missing intent event: {events:?}"
    );
    assert!(
        has_kind("node.tool_result"),
        "missing result event: {events:?}"
    );
}

#[tokio::test]
async fn merge_result_audit_failure_preserves_merge_and_reports_audit_error() {
    let dir = TempDir::new("worktree-merge-audit-fail");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("feature.txt"), b"feature\n").expect("write");
    git(&handle.path, &["add", "feature.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "feature"]);
    let base_head = head_sha(dir.path());
    let (state, app) = worktree_state_with_node(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let approval_body = json_body(response).await;
    let approval_id = approval_body["approval"]["id"].as_str().unwrap().to_owned();
    let mission_id = approval_body["approval"]["mission_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tool_call_id = approval_body["approval"]["tool_call_id"]
        .as_str()
        .unwrap()
        .to_owned();

    state.set_merge_audit_failure_for_testing(true);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["approval"]["state"], "approved");
    assert_eq!(body["merge"]["status"], "merged");
    assert_eq!(body["merge"]["audit_error"]["code"], "merge_audit_failed");
    assert_ne!(
        head_sha(dir.path()),
        base_head,
        "the real merge outcome must be preserved when result audit fails"
    );
    let merged = std::fs::read_to_string(dir.path().join("feature.txt")).expect("merged file");
    assert!(
        merged.contains("feature"),
        "unexpected merged file: {merged:?}"
    );

    let response = app
        .oneshot(get(&format!("/api/missions/{mission_id}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let events = body["events"].as_array().expect("events");
    let has_kind = |kind: &str| {
        events.iter().any(|event| {
            event["kind"] == kind
                && event["payload"]["tool_call_id"].as_str() == Some(tool_call_id.as_str())
        })
    };
    assert!(
        has_kind("node.tool_call"),
        "intent audit must still persist: {events:?}"
    );
    assert!(
        !has_kind("node.tool_result"),
        "injected result audit failure must not persist a result event: {events:?}"
    );
}

#[tokio::test]
async fn approving_merge_refuses_when_base_revision_drifted() {
    let dir = TempDir::new("worktree-merge-drift");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("feature.txt"), b"feature\n").expect("write");
    git(&handle.path, &["add", "feature.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "feature"]);
    let app = worktree_app_with_node(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    std::fs::write(dir.path().join("root.txt"), b"root\n").expect("write");
    git(dir.path(), &["add", "root.txt"]);
    git(dir.path(), &["commit", "-q", "-m", "root advance"]);
    let root_head = head_sha(dir.path());
    git(&handle.path, &["merge", "--no-edit", &root_head]);

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["approval"]["state"], "approved");
    assert_eq!(body["merge"]["status"], "failed");
    assert_eq!(body["merge"]["code"], "merge_base_drift");
    assert_eq!(head_sha(dir.path()), root_head);
    assert!(!dir.path().join("feature.txt").exists());
}

#[tokio::test]
async fn approving_conflicting_merge_reports_conflict_without_writing() {
    let dir = TempDir::new("worktree-merge-conflict");
    init_repo(dir.path());
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let node = NodeId::new();
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("README.md"), b"feature\n").expect("write");
    git(&handle.path, &["add", "README.md"]);
    git(&handle.path, &["commit", "-q", "-m", "feature readme"]);
    let app = worktree_app_with_node(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    std::fs::write(dir.path().join("README.md"), b"root\n").expect("write");
    git(dir.path(), &["add", "README.md"]);
    git(dir.path(), &["commit", "-q", "-m", "root readme"]);
    let root_head = head_sha(dir.path());

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "conflicts");
    assert_eq!(body["merge"]["paths"][0], "README.md");
    assert_eq!(head_sha(dir.path()), root_head);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("README.md")).expect("read"),
        "root\n"
    );
}

#[tokio::test]
async fn non_node_worktree_is_listable_statusable_and_merge_returns_404() {
    let dir = TempDir::new("worktree-orphan");
    init_repo(dir.path());
    let worktrees = dir.path().join(".hive").join("worktrees");
    let wt_path = worktrees.join("orphan");
    std::fs::create_dir_all(&worktrees).expect("worktrees dir");
    git(
        dir.path(),
        &[
            "worktree",
            "add",
            "-b",
            "feature/orphan",
            wt_path.to_str().unwrap(),
            "HEAD",
        ],
    );
    let app = worktree_app(dir.path());

    let response = app.clone().oneshot(get("/api/worktrees")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let id = body["worktrees"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(id, "orphan");

    let response = app
        .clone()
        .oneshot(get(&format!("/api/worktrees/{id}/status")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["branch"], "feature/orphan");

    let response = app
        .clone()
        .oneshot(get(&format!("/api/worktrees/{id}/diff")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let response = app
        .clone()
        .oneshot(post_json(&format!("/api/worktrees/{id}/merge"), json!({})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "worktree_not_owned"
    );
}

fn seeded_merge_app(
    root: &Path,
    node: NodeId,
) -> (Router, Arc<Mutex<Store>>, hive_types::MissionId) {
    let state = AppState::new(
        Store::open_in_memory().expect("store"),
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(root.to_path_buf());
    let store = state.store.clone();
    let mission_id = {
        let mut store = store.lock().unwrap();
        let mission = store.create_mission("m", "g", 0).expect("mission");
        let run = store.create_run(mission.mission_id, 0).expect("run");
        store
            .add_node_with_id(node, mission.mission_id, run.run_id, 3, 0)
            .expect("node");
        mission.mission_id
    };
    (build_router(state), store, mission_id)
}

fn feature_worktree(root: &Path, node: NodeId) {
    let manager = WorktreeManager::new(root.to_path_buf());
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("feature.txt"), b"feature\n").expect("write");
    git(&handle.path, &["add", "feature.txt"]);
    git(&handle.path, &["commit", "-q", "-m", "feature"]);
}

#[tokio::test]
async fn approving_merge_writes_tool_facts_audit_and_consumed_timestamp() {
    use hive_types::AttemptNo;

    let dir = TempDir::new("merge-audit-facts");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let base_head = head_sha(dir.path());
    let (app, store, mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "merged");
    assert!(
        body["approval"]["consumed_at_ms"].as_i64().is_some(),
        "consumed_at_ms must be present after consumption: {body}"
    );
    assert_ne!(head_sha(dir.path()), base_head);

    let store = store.lock().unwrap();
    let states = store
        .side_effect_states(node, AttemptNo::FIRST)
        .expect("side effects");
    assert_eq!(states.len(), 1);
    assert!(matches!(states[0], hive_store::SideEffectState::Completed));
    assert!(store.verify_tool_audit_chain().expect("audit chain"));
    let audit = store
        .tool_audit_entries_for_mission(mission_id)
        .expect("audit entries");
    assert_eq!(audit.len(), 2, "intent + result audit links: {audit:?}");
    assert_eq!(audit[0].event_kind, "node.tool_call");
    assert_eq!(audit[1].event_kind, "node.tool_result");
}

#[tokio::test]
async fn concurrent_merge_approvals_have_single_winner_and_one_merge_commit() {
    let dir = TempDir::new("merge-concurrent");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let base_head = head_sha(dir.path());
    let (app, _store, _mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut handles = Vec::new();
    for _ in 0..10 {
        let app = app.clone();
        let approval_id = approval_id.clone();
        handles.push(tokio::spawn(async move {
            let response = app
                .oneshot(post_json(
                    &format!("/api/approvals/{approval_id}"),
                    json!({"decision": "approve"}),
                ))
                .await
                .unwrap();
            (response.status(), json_body(response).await)
        }));
    }

    let mut winners = 0;
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            assert_eq!(body["merge"]["status"], "merged");
            winners += 1;
        } else {
            let code = body["error"]["code"].as_str().unwrap_or("");
            assert_eq!(code, "approval_not_pending");
        }
    }
    assert_eq!(winners, 1);

    let count = std::process::Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args([
            "rev-list",
            "--count",
            "--merges",
            &format!("{base_head}..HEAD"),
        ])
        .output()
        .expect("git rev-list");
    assert!(
        count.status.success(),
        "rev-list failed: {}",
        String::from_utf8_lossy(&count.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&count.stdout).trim(),
        "1",
        "exactly one merge commit must be written (--no-ff adds the feature commit too)"
    );
}

#[tokio::test]
async fn approving_merge_refuses_attempt_drift() {
    use hive_types::AttemptNo;

    let dir = TempDir::new("merge-attempt-drift");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let root_head = head_sha(dir.path());
    let (app, store, _mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    {
        let mut store = store.lock().unwrap();
        store
            .update_node_state(node, hive_types::NodeState::Ready, 0)
            .expect("ready");
        store
            .claim_node(
                node,
                &hive_types::LeaseToken::generate(),
                "drift",
                10_000,
                AttemptNo::new(2).expect("attempt"),
                0,
            )
            .expect("claim");
    }

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "failed");
    assert_eq!(body["merge"]["code"], "merge_attempt_drift");
    assert_eq!(head_sha(dir.path()), root_head);
}

#[tokio::test]
async fn approving_merge_refuses_lease_drift() {
    use hive_types::{LeaseToken, NodeState};

    let dir = TempDir::new("merge-lease-drift");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let root_head = head_sha(dir.path());
    let (app, store, _mission_id) = seeded_merge_app(dir.path(), node);

    {
        let mut store = store.lock().unwrap();
        store
            .update_node_state(node, NodeState::Ready, 0)
            .expect("ready");
        store
            .lease_node(node, &LeaseToken::generate(), "owner", 10_000, 0)
            .expect("lease");
    }

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    {
        let mut store = store.lock().unwrap();
        store
            .update_node_state(node, NodeState::Ready, 0)
            .expect("ready");
        store
            .lease_node(node, &LeaseToken::generate(), "owner", 10_000, 0)
            .expect("re-lease");
    }

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "failed");
    assert_eq!(body["merge"]["code"], "merge_lease_drift");
    assert_eq!(head_sha(dir.path()), root_head);
}

#[tokio::test]
async fn approving_merge_refuses_dirty_worktree() {
    let dir = TempDir::new("merge-dirty");
    init_repo(dir.path());
    let node = NodeId::new();
    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let handle = manager.create(node, "HEAD").expect("create");
    std::fs::write(handle.path.join("dirty.txt"), b"dirty").expect("dirty");
    let (app, _store, _mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(response).await["error"]["code"], "worktree_dirty");
}

#[tokio::test]
async fn approving_merge_refuses_branch_change() {
    let dir = TempDir::new("merge-branch-drift");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let root_head = head_sha(dir.path());
    let (app, _store, _mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let manager = WorktreeManager::new(dir.path().to_path_buf());
    let handle = manager.find(node).expect("find").expect("handle");
    git(&handle.path, &["checkout", "-q", "-b", "feature/renamed"]);

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "failed");
    assert!(
        matches!(
            body["merge"]["code"].as_str(),
            Some("merge_worktree_mismatch") | Some("worktree_not_found")
        ),
        "branch change must refuse the merge: {body}"
    );
    assert_eq!(head_sha(dir.path()), root_head);
}

#[tokio::test]
async fn fs_write_approval_diff_uses_sandbox_not_project_root() {
    use std::path::PathBuf;

    use hive_llm::MockTransport;
    use hive_server::RuntimeConfig;
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let dir = TempDir::new("fs-write-sandbox");
    init_repo(dir.path());
    std::fs::write(dir.path().join("same.txt"), b"PROJECT\n").expect("project file");

    let sandbox = std::env::temp_dir().join(format!(
        "hive-server-sandbox-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&sandbox).expect("sandbox dir");
    std::fs::write(sandbox.join("same.txt"), b"SANDBOX\n").expect("sandbox file");

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let approval = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "sandbox-write".to_owned(),
            arguments_preview: json!({"path": "same.txt", "content": "SANDBOX\nadded\n"})
                .to_string(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("approval");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(dir.path().to_path_buf())
    .with_runtime(
        PathBuf::from("db.sqlite"),
        RuntimeConfig {
            sandbox_dir: sandbox.clone(),
            ..RuntimeConfig::default()
        },
        Arc::new(MockTransport::default()),
    );
    let app = build_router(state);

    let response = app
        .oneshot(get(&format!("/api/approvals/{}", approval.approval_id)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["diff"]["path"], "same.txt");
    let patch = body["diff"]["patch"].as_str().unwrap_or_default();
    assert!(
        patch.contains("SANDBOX"),
        "diff must read the sandbox file, not the project root: {patch}"
    );
    assert!(
        !patch.contains("PROJECT"),
        "diff must not fall back to the project root: {patch}"
    );

    let _ = std::fs::remove_dir_all(&sandbox);
}

#[tokio::test]
async fn fs_write_approval_diff_returns_null_for_escape_path() {
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let dir = TempDir::new("fs-write-escape");
    init_repo(dir.path());
    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let approval = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "escape".to_owned(),
            arguments_preview: json!({"path": "../outside.txt", "content": "x\n"}).to_string(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("approval");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(dir.path().to_path_buf());
    let app = build_router(state);

    let response = app
        .oneshot(get(&format!("/api/approvals/{}", approval.approval_id)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["diff"], Value::Null);
}

#[cfg(windows)]
fn try_create_junction(link: &Path, target: &Path) -> bool {
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    matches!(status, Ok(status) if status.success())
}

#[tokio::test]
#[cfg(windows)]
async fn fs_write_approval_diff_returns_null_for_junction_escape() {
    use hive_store::ApprovalInput;
    use hive_types::{AttemptNo, LeaseToken, ToolCallId};

    let outside = TempDir::new("fs-write-junction-outside");
    std::fs::write(outside.path().join("secret.txt"), b"outside").expect("outside");
    let dir = TempDir::new("fs-write-junction");
    init_repo(dir.path());
    let link = dir.path().join("link");
    if !try_create_junction(&link, outside.path()) {
        eprintln!("SKIP: junction creation unavailable; escape defense not exercised");
        return;
    }

    let mut store = Store::open_in_memory().expect("store");
    let mission = store.create_mission("m", "g", 0).expect("mission");
    let run = store.create_run(mission.mission_id, 0).expect("run");
    let node = store
        .add_node(mission.mission_id, run.run_id, 3, 0)
        .expect("node");
    let approval = store
        .create_approval(&ApprovalInput {
            mission_id: mission.mission_id,
            run_id: Some(run.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "fs.write".to_owned(),
            tool_version: 1,
            request_hash: "junction".to_owned(),
            arguments_preview: json!({"path": "link/secret.txt", "content": "changed\n"})
                .to_string(),
            policy_version: "v1".to_owned(),
            attempt_no: AttemptNo::FIRST,
            lease_token: LeaseToken::generate(),
            expires_at_ms: hive_store::now_ms() + 60_000,
        })
        .expect("approval");

    let state = AppState::new(
        store,
        catalog(),
        "demo".to_owned(),
        "127.0.0.1".to_owned(),
        8765,
    )
    .with_workspace_root(dir.path().to_path_buf());
    let app = build_router(state);

    let response = app
        .oneshot(get(&format!("/api/approvals/{}", approval.approval_id)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["diff"], Value::Null);
}

#[tokio::test]
async fn approving_merge_rejects_replay_after_consumption() {
    let dir = TempDir::new("merge-replay");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let (app, _store, _mission_id) = seeded_merge_app(dir.path(), node);

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["merge"]["status"], "merged");

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "approval_not_pending"
    );
}

#[tokio::test]
async fn approving_merge_refuses_budget_exceeded() {
    use hive_store::{BudgetDimension, BudgetLimits};

    let dir = TempDir::new("merge-budget");
    init_repo(dir.path());
    let node = NodeId::new();
    feature_worktree(dir.path(), node);
    let base_head = head_sha(dir.path());
    let (app, store, _mission_id) = seeded_merge_app(dir.path(), node);

    {
        let mut store = store.lock().unwrap();
        store
            .set_budget(
                "node",
                &node.to_string(),
                BudgetDimension::ToolCalls,
                None,
                BudgetLimits {
                    hard_limit: Some(0),
                    soft_limit: None,
                },
                hive_store::now_ms(),
            )
            .expect("budget");
    }

    let response = app
        .clone()
        .oneshot(post_json(
            &format!("/api/worktrees/{}/merge", node.prefixed()),
            json!({}),
        ))
        .await
        .unwrap();
    let approval_id = json_body(response).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = app
        .oneshot(post_json(
            &format!("/api/approvals/{approval_id}"),
            json!({"decision": "approve"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["merge"]["status"], "failed");
    assert_eq!(body["merge"]["code"], "merge_budget_exceeded");
    assert_eq!(head_sha(dir.path()), base_head);
}
