use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path as FsPath;

use hive_llm::ModelCapabilities;
use hive_runtime::{global_metrics, METRIC_BUDGET_EXCEEDED_TOTAL};
use hive_store::{
    AgentMessageRole, ApprovalDecision, ApprovalInput, ApprovalRecord, ArtifactRecord,
    MissionListRecord, MissionRecord, NodeRecord, RoutineRecord, RunRecord, TranscriptMessage,
    TranscriptTurn, UserTranscriptMessage,
};
use hive_types::{
    observe_mission, ApprovalId, ApprovalState, ArtifactId, EventId, EventInput, EventKind,
    LeaseToken, MissionId, NodeId, NodeState, RoutineId, ToolCallId,
};
use hive_workspace::{MergeOutcome, WorkspaceError, WorktreeManager};

use crate::error::ApiError;
use crate::state::AppState;
use crate::{json_response, MAX_BODY_BYTES};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyQuery {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MissionsQuery {
    limit: Option<u64>,
    offset: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsQuery {
    mission_id: Option<String>,
    after_seq: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MissionDetailQuery {
    events_after_seq: Option<u64>,
    events_limit: Option<u64>,
    runs_limit: Option<u64>,
    nodes_limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptQuery {
    turn_limit: Option<u64>,
    turn_offset: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactQuery {
    download: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeDiffQuery {
    path: Option<String>,
    base: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateMissionBody {
    title: Option<String>,
    goal: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageBody {
    content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideBody {
    decision: String,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRoutineBody {
    name: String,
    goal: String,
    schedule: String,
    timezone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRoutineBody {
    enabled: Option<bool>,
    schedule: Option<String>,
}

pub async fn health(State(state): State<AppState>) -> Result<Response, ApiError> {
    let (schema_version, store_status, snapshot, retained_since_seq) = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let schema_version = store.schema_version().map_err(ApiError::store)?;
        let retained_since_seq = store.retained_since_seq().map_err(ApiError::store)?;
        let store_status = if schema_version == hive_store::SCHEMA_VERSION {
            "ok"
        } else {
            "unmigrated"
        };
        let snapshot = store.state_snapshot().map_err(ApiError::store)?;
        (schema_version, store_status, snapshot, retained_since_seq)
    };
    let metrics = global_metrics().snapshot();
    let model_catalog_ready = !state.catalog.is_empty();
    let budget_exceeded = budget_exceeded_by_dimension(&metrics);
    let budget_degraded = budget_exceeded
        .as_object()
        .map(|entries| !entries.is_empty())
        .unwrap_or(false);
    let status = if snapshot.pending_approval_count > 0 || budget_degraded {
        "degraded"
    } else {
        "ready"
    };
    Ok(json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "schema_version": schema_version,
            "event_schema_version": hive_types::EVENT_SCHEMA_VERSION,
            "mode": state.mode,
            "model_catalog_ready": model_catalog_ready,
            "authentication_required": state.authentication_required(),
            "approver_identity": "unauthenticated_local_console",
            "status": status,
            "checks": {
                "database": store_status,
                "model_catalog": if model_catalog_ready { "ready" } else { "unavailable" },
                "approvals": if snapshot.pending_approval_count > 0 { "degraded" } else { "ready" },
                "budget": if budget_degraded { "degraded" } else { "ready" },
            },
            "budget": {
                "exceeded_total": budget_exceeded,
            },
            "metrics": metrics,
            "retained_since_seq": retained_since_seq,
        }),
    ))
}

pub async fn health_live(State(state): State<AppState>) -> Result<Response, ApiError> {
    let database_ok = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.journal_mode().map_err(ApiError::store).is_ok()
    };
    if !database_ok {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "database liveness check failed",
        ));
    }
    Ok(json_response(
        StatusCode::OK,
        json!({ "status": "live", "ok": true }),
    ))
}

pub async fn health_ready(State(state): State<AppState>) -> Result<Response, ApiError> {
    let schema_version = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.schema_version().map_err(ApiError::store)?
    };
    if schema_version != hive_store::SCHEMA_VERSION || state.catalog.is_empty() {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "service is not ready",
        ));
    }
    Ok(json_response(
        StatusCode::OK,
        json!({ "status": "ready", "ok": true, "model_catalog": "ready" }),
    ))
}

fn budget_exceeded_by_dimension(metrics: &Value) -> Value {
    let mut totals = serde_json::Map::new();
    if let Some(entries) = metrics.as_object() {
        for (name, entry) in entries {
            if name != METRIC_BUDGET_EXCEEDED_TOTAL
                && !name.starts_with(&format!("{}|", METRIC_BUDGET_EXCEEDED_TOTAL))
            {
                continue;
            }
            let dimension = entry["labels"]["label"].as_str().unwrap_or("other");
            let count = entry["value"].as_u64().unwrap_or(0);
            let slot = totals
                .entry(dimension.to_owned())
                .or_insert_with(|| Value::from(0));
            *slot = Value::from(slot.as_u64().unwrap_or(0) + count);
        }
    }
    Value::Object(totals)
}

pub async fn state(
    State(state): State<AppState>,
    query: Result<Query<EmptyQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    parse_query(query)?;
    let snapshot = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.state_snapshot().map_err(ApiError::store)?
    };
    let missions: Vec<Value> = snapshot
        .missions
        .iter()
        .map(mission_list_json)
        .collect::<Result<_, _>>()?;
    let approvals: Vec<Value> = snapshot
        .approvals
        .iter()
        .map(approval_json)
        .collect::<Result<_, _>>()?;
    Ok(json_response(
        StatusCode::OK,
        json!({
            "schema_version": hive_store::SCHEMA_VERSION,
            "event_schema_version": hive_types::EVENT_SCHEMA_VERSION,
            "last_seq": snapshot.last_seq,
            "config": config_json(&state),
            "missions": missions,
            "approvals": approvals,
            "stats": {
                "missions": snapshot.mission_count,
                "runs": snapshot.run_count,
                "nodes": snapshot.node_count,
                "events": snapshot.event_count,
                "pending_approvals": snapshot.pending_approval_count,
            },
        }),
    ))
}

pub async fn list_missions(
    State(state): State<AppState>,
    query: Result<Query<MissionsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let params = parse_query(query)?;
    let limit = params.limit.unwrap_or(60).clamp(1, 200);
    let offset = params.offset.unwrap_or(0);
    let missions = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .list_missions(limit, offset)
            .map_err(ApiError::store)?
    };
    let latest = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.latest_seq().map_err(ApiError::store)?
    };
    let missions: Vec<Value> = missions
        .iter()
        .map(mission_list_json)
        .collect::<Result<_, _>>()?;
    Ok(json_response(
        StatusCode::OK,
        json!({ "missions": missions, "last_seq": latest }),
    ))
}

pub async fn create_mission(
    State(state): State<AppState>,
    body: Body,
) -> Result<Response, ApiError> {
    let payload: CreateMissionBody = json_body(body).await?;
    let goal = payload.goal.trim();
    if goal.is_empty() || goal.len() > 16 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "goal must be 1..=16 KiB after trim",
        ));
    }
    let title = payload.title.unwrap_or_default().trim().to_owned();
    if title.len() > 16 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "title must be <= 16 KiB",
        ));
    }
    let (mission, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let now = hive_store::now_ms();
        let mission = store
            .create_mission(&title, goal, now)
            .map_err(ApiError::store)?;
        let event = EventInput {
            event_id: EventId::new(),
            kind: EventKind::MissionCreated,
            mission_id: mission.mission_id,
            run_id: None,
            node_id: None,
            session_id: None,
            attempt_no: None,
            trace_id: None,
            payload: json!({ "title": title, "goal": goal }),
        };
        let envelope = store.append_event(&event).map_err(ApiError::store)?;
        (mission, envelope)
    };
    state.broadcast(&envelope);
    if let Err(error) = state.start_mission(mission.mission_id) {
        eprintln!("mission auto-start failed: {error}");
    }
    let observation = observe_mission(mission.state, false, false);
    let mut mission_value = mission_json(&mission, observation, Some(envelope.seq), 0)?;
    mission_value["last_seq"] = json!(envelope.seq);
    Ok(json_response(
        StatusCode::CREATED,
        json!({ "mission": mission_value, "last_seq": envelope.seq }),
    ))
}

pub async fn get_mission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<MissionDetailQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let params = parse_query(query)?;
    let events_after_seq = params.events_after_seq.unwrap_or(0);
    let events_limit = params.events_limit.unwrap_or(500).clamp(1, 2000);
    let runs_limit = params.runs_limit.unwrap_or(1000).max(1);
    let nodes_limit = params.nodes_limit.unwrap_or(2000).max(1);
    let snapshot = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .mission_snapshot(
                mission_id,
                events_after_seq,
                events_limit,
                runs_limit,
                nodes_limit,
            )
            .map_err(ApiError::store)?
            .ok_or_else(|| ApiError::not_found("not_found", format!("mission {mission_id}")))?
    };
    let runnable = snapshot.nodes.iter().any(node_runnable);
    let pending = snapshot
        .approvals
        .iter()
        .any(|approval| approval.state == ApprovalState::Pending);
    let observation = observe_mission(snapshot.mission.state, runnable, pending);
    let mission = mission_json(
        &snapshot.mission,
        observation,
        snapshot.last_seq,
        snapshot
            .approvals
            .iter()
            .filter(|approval| approval.state == ApprovalState::Pending)
            .count() as u64,
    )?;
    let runs: Vec<Value> = snapshot.runs.iter().map(run_json).collect();
    let dependencies = state.plan_dependencies(mission_id)?;
    let nodes: Vec<Value> = snapshot
        .nodes
        .iter()
        .map(|node| node_json_with_deps(node, &dependencies))
        .collect();
    let approvals: Vec<Value> = snapshot
        .approvals
        .iter()
        .map(approval_json)
        .collect::<Result<_, _>>()?;
    let artifacts: Vec<Value> = snapshot.artifacts.iter().map(artifact_meta_json).collect();
    let messages: Vec<Value> = snapshot.messages.iter().map(envelope_json).collect();
    let events: Vec<Value> = snapshot.events.iter().map(envelope_json).collect();
    Ok(json_response(
        StatusCode::OK,
        json!({
            "mission": mission,
            "runs": runs,
            "nodes": nodes,
            "events": events,
            "artifacts": artifacts,
            "messages": messages,
            "approvals": approvals,
            "last_seq": snapshot.last_seq,
        }),
    ))
}

pub async fn transcript(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<TranscriptQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let params = parse_query(query)?;
    let turn_limit = params.turn_limit.unwrap_or(50).clamp(1, 200);
    let turn_offset = params.turn_offset.unwrap_or(0);
    let page = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        if store
            .get_mission(mission_id)
            .map_err(ApiError::store)?
            .is_none()
        {
            return Err(ApiError::not_found(
                "mission_not_found",
                format!("mission {mission_id}"),
            ));
        }
        store
            .read_transcript(mission_id, turn_offset, turn_limit)
            .map_err(ApiError::store)?
    };
    let turns: Vec<Value> = page.turns.iter().map(transcript_turn_json).collect();
    let user_messages: Vec<Value> = page
        .user_messages
        .iter()
        .map(user_transcript_message_json)
        .collect();
    let next_turn_offset = page
        .has_more
        .then_some(turn_offset + page.turns.len() as u64);
    Ok(json_response(
        StatusCode::OK,
        json!({
            "mission_id": mission_id.to_string(),
            "schema_version": hive_store::TRANSCRIPT_SCHEMA_VERSION,
            "last_seq": page.last_seq,
            "has_more": page.has_more,
            "next_turn_offset": next_turn_offset,
            "turns": turns,
            "user_messages": user_messages,
        }),
    ))
}

pub async fn models(State(state): State<AppState>) -> Result<Response, ApiError> {
    let mut items = Vec::new();
    for id in state.catalog.ids() {
        let model = state
            .catalog
            .require(id)
            .map_err(|error| ApiError::internal(error.to_string()))?;
        items.push(model_capability_json(model));
    }
    let count = items.len();
    Ok(json_response(
        StatusCode::OK,
        json!({
            "models": items,
            "count": count,
            "generated_at_ms": hive_store::now_ms(),
        }),
    ))
}

pub async fn post_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Body,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let payload: MessageBody = json_body(body).await?;
    let content = payload.content.trim();
    if content.is_empty() || content.len() > 16 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "content must be 1..=16 KiB after trim",
        ));
    }
    let (mission, envelope, _queued_run) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .append_user_message_and_queue_run(mission_id, content, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    let observation = observe_mission(mission.state, false, false);
    let mut mission_value = mission_json(&mission, observation, Some(envelope.seq), 0)?;
    mission_value["last_seq"] = json!(envelope.seq);
    Ok(json_response(
        StatusCode::CREATED,
        json!({
            "message": {
                "mission_id": mission_id.to_string(),
                "content": content,
                "seq": envelope.seq,
            },
            "mission": mission_value,
            "last_seq": envelope.seq,
        }),
    ))
}

pub async fn events(
    State(state): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !accept.contains("text/event-stream") {
        return Err(ApiError::new(
            StatusCode::NOT_ACCEPTABLE,
            "unsupported_media_type",
            "Accept must include text/event-stream",
        ));
    }
    let params = parse_query(query)?;
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok());
    let after_seq = match (last_event_id, params.after_seq) {
        (Some(header_value), Some(query_value)) => {
            let header_seq = parse_cursor(header_value)?;
            let query_seq = parse_cursor(&query_value)?;
            if header_seq != query_seq {
                return Err(ApiError::bad_request(
                    "invalid_cursor",
                    "Last-Event-ID and after_seq disagree",
                ));
            }
            header_seq
        }
        (Some(header_value), None) => parse_cursor(header_value)?,
        (None, Some(query_value)) => parse_cursor(&query_value)?,
        (None, None) => 0,
    };
    let mission_id = match params.mission_id {
        Some(value) => Some(parse_mission_id(&value)?),
        None => None,
    };

    let (backlog, latest, retained_since_seq) = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        if let Some(mission_id) = mission_id {
            if store
                .get_mission(mission_id)
                .map_err(ApiError::store)?
                .is_none()
            {
                return Err(ApiError::not_found(
                    "mission_not_found",
                    format!("mission {mission_id}"),
                ));
            }
        }
        let retained_since_seq = store.retained_since_seq().map_err(ApiError::store)?;
        let (backlog, latest) = store
            .read_events_for_sse(mission_id, after_seq)
            .map_err(ApiError::store)?;
        (backlog, latest, retained_since_seq)
    };
    let latest_seq = latest.unwrap_or(0);
    if after_seq > latest_seq && after_seq > retained_since_seq {
        return Err(ApiError::conflict(
            "sequence_ahead",
            "local cursor is ahead of server sequence",
        ));
    }
    state
        .latest_seq
        .store(latest_seq, std::sync::atomic::Ordering::Relaxed);

    let rx = state.events_tx.subscribe();
    if after_seq < retained_since_seq {
        let snapshot_hint = json!({
            "snapshot_required": true,
            "retained_since_seq": retained_since_seq,
            "after_seq": after_seq,
        });
        return Ok(json_response(StatusCode::CONFLICT, snapshot_hint));
    }
    let body_stream = crate::sse::sse_stream(backlog, rx, state.latest_seq.clone());
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from_stream(body_stream))
        .expect("valid sse response");
    Ok(response)
}

pub async fn decide_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Body,
) -> Result<Response, ApiError> {
    let approval_id = parse_approval_id(&id)?;
    let payload: DecideBody = json_body(body).await?;
    let decision = match payload.decision.as_str() {
        "approve" => ApprovalDecision::Approved,
        "reject" => ApprovalDecision::Rejected,
        _ => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "decision must be approve or reject",
            ))
        }
    };
    let note = payload
        .note
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();
    if note.len() > 4 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "note must be <= 4 KiB",
        ));
    }

    let (approval, node, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let current = store
            .get_approval(approval_id)
            .map_err(ApiError::store)?
            .ok_or_else(|| ApiError::not_found("not_found", format!("approval {approval_id}")))?;
        if current.state != ApprovalState::Pending {
            return Err(ApiError::bad_request(
                "approval_not_pending",
                "approval is not pending",
            ));
        }
        let now = hive_store::now_ms();
        let decided = match store.decide_approval(approval_id, decision, "local_console", now) {
            Ok(record) => record,
            Err(hive_store::StoreError::ApprovalConflict(message))
                if message.contains("expired") =>
            {
                return Err(ApiError::bad_request(
                    "approval_expired",
                    "approval expired before decision",
                ));
            }
            Err(error) => return Err(ApiError::store(error)),
        };
        let node = store.get_node(decided.node_id).map_err(ApiError::store)?;
        let event = EventInput {
            event_id: EventId::new(),
            kind: EventKind::NodeApprovalDecided,
            mission_id: decided.mission_id,
            run_id: decided.run_id,
            node_id: Some(decided.node_id),
            session_id: decided.session_id,
            attempt_no: Some(decided.attempt_no),
            trace_id: None,
            payload: json!({
                "approval_id": decided.approval_id.to_string(),
                "decision": decided.state.as_str(),
                "note": note,
            }),
        };
        let envelope = store.append_event(&event).map_err(ApiError::store)?;
        (decided, node, envelope)
    };
    state.broadcast(&envelope);
    let merge = if approval.state == ApprovalState::Approved && approval.tool_name == "git.merge" {
        let merge_state = state.clone();
        let merge_approval = approval.clone();
        tokio::task::spawn_blocking(move || execute_merge_approval(&merge_state, &merge_approval))
            .await
            .map_err(join_error)??
    } else {
        Value::Null
    };
    let approval = if merge.is_null() {
        approval
    } else {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .get_approval(approval.approval_id)
            .map_err(ApiError::store)?
            .unwrap_or(approval)
    };
    Ok(json_response(
        StatusCode::OK,
        json!({
            "approval": approval_json(&approval)?,
            "node": node.as_ref().map(node_json).unwrap_or(Value::Null),
            "last_seq": envelope.seq,
            "merge": merge,
        }),
    ))
}

pub async fn get_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let approval_id = parse_approval_id(&id)?;
    let (approval, arguments) = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let approval = store
            .get_approval(approval_id)
            .map_err(ApiError::store)?
            .ok_or_else(|| ApiError::not_found("not_found", format!("approval {approval_id}")))?;
        let arguments = store
            .find_agent_message_arguments(approval.tool_call_id)
            .map_err(ApiError::store)?;
        (approval, arguments)
    };
    let mut value = approval_json(&approval)?;
    value["arguments"] = arguments
        .as_deref()
        .map(mask_secrets)
        .map(|redacted| serde_json::from_str::<Value>(&redacted).unwrap_or(Value::String(redacted)))
        .unwrap_or(Value::Null);
    value["arguments_preview"] = json!(redact_tool_text(&approval.arguments_preview));
    let workspace_root = state.workspace_root.clone();
    let sandbox_dir = state
        .runtime_config
        .as_ref()
        .map(|config| config.sandbox_dir.clone());
    let approval_for_diff = approval.clone();
    let arguments_for_diff = arguments.clone();
    value["diff"] = tokio::task::spawn_blocking(move || {
        approval_diff(
            workspace_root.as_deref(),
            sandbox_dir.as_deref(),
            &approval_for_diff,
            arguments_for_diff.as_deref(),
        )
    })
    .await
    .map_err(join_error)?;
    Ok(json_response(StatusCode::OK, value))
}

pub async fn list_worktrees(State(state): State<AppState>) -> Result<Response, ApiError> {
    let root = workspace_root(&state)?.to_path_buf();
    let items = tokio::task::spawn_blocking(move || -> Result<Vec<Value>, ApiError> {
        let manager = WorktreeManager::new(root);
        let handles = manager.list().map_err(workspace_error)?;
        let mut items = Vec::with_capacity(handles.len());
        for handle in &handles {
            let base_revision = manager.base_revision(handle).map_err(workspace_error)?;
            let status = manager.status(handle).map_err(workspace_error)?;
            items.push(json!({
                "id": manager.worktree_id(handle),
                "path": handle.path.display().to_string(),
                "branch": handle.branch,
                "base_revision": base_revision,
                "status": if status.dirty { "dirty" } else { "clean" },
                "dirty": status.dirty,
            }));
        }
        Ok(items)
    })
    .await
    .map_err(join_error)??;
    Ok(json_response(StatusCode::OK, json!({ "worktrees": items })))
}

pub async fn worktree_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let root = workspace_root(&state)?.to_path_buf();
    let body = tokio::task::spawn_blocking(move || -> Result<Value, ApiError> {
        let manager = WorktreeManager::new(root);
        let handle = find_worktree_in(&manager, &id)?;
        let summary = manager.status_summary(&handle).map_err(workspace_error)?;
        Ok(json!({
            "branch": summary.branch,
            "ahead": summary.ahead,
            "behind": summary.behind,
            "staged": summary.staged,
            "unstaged": summary.unstaged,
            "untracked": summary.untracked,
        }))
    })
    .await
    .map_err(join_error)??;
    Ok(json_response(StatusCode::OK, body))
}

pub async fn worktree_diff(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<WorktreeDiffQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let params = parse_query(query)?;
    let root = workspace_root(&state)?.to_path_buf();
    let base = params.base.clone();
    let path = params
        .path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let body = tokio::task::spawn_blocking(move || -> Result<Value, ApiError> {
        let manager = WorktreeManager::new(root);
        let handle = find_worktree_in(&manager, &id)?;
        let base = match base.as_deref() {
            None => manager.base_revision(&handle).map_err(workspace_error)?,
            Some(value) => value.to_owned(),
        };
        let path = path.as_deref().map(FsPath::new);
        let diff = manager
            .diff(&handle, &base, path)
            .map_err(workspace_error)?;
        let (patch, truncated) = truncate_diff_patch(&diff.patch);
        Ok(json!({
            "path": diff.path,
            "base": diff.base,
            "patch": patch,
            "truncated": truncated,
            "stats": {
                "additions": diff.additions,
                "deletions": diff.deletions,
            },
        }))
    })
    .await
    .map_err(join_error)??;
    Ok(json_response(StatusCode::OK, body))
}

pub async fn merge_worktree(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let root = workspace_root(&state)?.to_path_buf();
    let (node_id, worktree_id, branch, base_revision) = tokio::task::spawn_blocking(
        move || -> Result<(NodeId, String, String, String), ApiError> {
            let manager = WorktreeManager::new(root);
            let handle = find_worktree_in(&manager, &id)?;
            let base_revision = manager.base_revision(&handle).map_err(workspace_error)?;
            let status = manager.status(&handle).map_err(workspace_error)?;
            if status.dirty {
                return Err(ApiError::conflict(
                    "worktree_dirty",
                    "worktree has uncommitted changes; commit or clean before requesting merge",
                ));
            }
            let worktree_id = manager.worktree_id(&handle);
            let node_id = handle.node_id.ok_or_else(|| {
                ApiError::not_found("worktree_not_owned", "worktree is not owned by a node")
            })?;
            Ok((node_id, worktree_id, handle.branch, base_revision))
        },
    )
    .await
    .map_err(join_error)??;
    let request_hash = merge_request_hash(&worktree_id, &branch, &base_revision);
    let arguments_preview = json!({
        "worktree_id": worktree_id,
        "branch": branch,
        "base_revision": base_revision,
        "target_ref": "HEAD",
    })
    .to_string();

    let approval = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let node = store
            .get_node(node_id)
            .map_err(ApiError::store)?
            .ok_or_else(|| {
                ApiError::not_found(
                    "worktree_node_not_found",
                    format!("owning node {node_id} not found"),
                )
            })?;
        let now = hive_store::now_ms();
        if store
            .find_pending_approval_by_hash(node.node_id, "git.merge", &request_hash, now)
            .map_err(ApiError::store)?
            .is_some()
        {
            return Err(ApiError::conflict(
                "merge_already_pending",
                "a pending merge request already exists for this worktree",
            ));
        }
        let input = ApprovalInput {
            mission_id: node.mission_id,
            run_id: Some(node.run_id),
            node_id: node.node_id,
            session_id: None,
            tool_call_id: ToolCallId::new(),
            tool_name: "git.merge".to_owned(),
            tool_version: 1,
            request_hash,
            arguments_preview,
            policy_version: "review/v1".to_owned(),
            attempt_no: node.attempt_no,
            lease_token: node
                .lease_token
                .clone()
                .unwrap_or_else(LeaseToken::generate),
            expires_at_ms: now + 600_000,
        };
        store.create_approval(&input).map_err(ApiError::store)?
    };

    Ok(json_response(
        StatusCode::CREATED,
        json!({ "approval": approval_json(&approval)? }),
    ))
}

static MERGE_EXECUTION_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct MergeApprovalArgs {
    worktree_id: String,
    branch: String,
    base_revision: String,
    target_ref: String,
}

fn parse_merge_approval_args(approval: &ApprovalRecord) -> Result<MergeApprovalArgs, String> {
    let value: Value = serde_json::from_str(&approval.arguments_preview)
        .map_err(|error| format!("invalid merge arguments: {error}"))?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| format!("merge arguments missing `{name}`"))
    };
    Ok(MergeApprovalArgs {
        worktree_id: field("worktree_id")?,
        branch: field("branch")?,
        base_revision: field("base_revision")?,
        target_ref: value
            .get("target_ref")
            .and_then(Value::as_str)
            .unwrap_or("HEAD")
            .to_owned(),
    })
}

fn merge_failure(code: &str, message: impl Into<String>) -> Value {
    json!({ "status": "failed", "code": code, "message": message.into() })
}

fn merge_tool_event(
    approval: &ApprovalRecord,
    kind: EventKind,
    extra: Value,
) -> (EventInput, Value) {
    let mut payload = json!({
        "tool_call_id": approval.tool_call_id.to_string(),
        "tool_name": &approval.tool_name,
        "tool_version": approval.tool_version,
        "request_hash": &approval.request_hash,
    });
    if let (Some(payload), Some(extra)) = (payload.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            payload.insert(key.clone(), value.clone());
        }
    }
    let event = EventInput {
        event_id: EventId::new(),
        kind,
        mission_id: approval.mission_id,
        run_id: approval.run_id,
        node_id: Some(approval.node_id),
        session_id: approval.session_id,
        attempt_no: Some(approval.attempt_no),
        trace_id: None,
        payload: payload.clone(),
    };
    (event, payload)
}

/// Persist a merge tool lifecycle event through the unified tool audit path,
/// append its `tool_audit` hash-chain link, and broadcast it over SSE.
///
/// The approval is the trust root: the event, the `tool_calls` fact row, the
/// budget and the `tool_audit` hash link are all written in one immediate
/// transaction by [`hive_store::Store::append_approval_tool_event`]. SSE is
/// broadcast only after that transaction commits.
fn emit_merge_tool_event(
    state: &AppState,
    approval: &ApprovalRecord,
    kind: EventKind,
    extra: Value,
) -> Result<hive_types::EventEnvelope, ApiError> {
    let (event, payload) = merge_tool_event(approval, kind, extra);
    let envelope = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .append_approval_tool_event(approval.approval_id, &event, payload, hive_store::now_ms())
            .map_err(merge_tool_store_error)?
    };
    state.broadcast(&envelope);
    Ok(envelope)
}

fn merge_tool_store_error(error: hive_store::StoreError) -> ApiError {
    match error {
        hive_store::StoreError::StaleExecution => ApiError::conflict(
            "merge_approval_stale",
            "approval no longer matches the node execution",
        ),
        hive_store::StoreError::ApprovalConflict(message)
        | hive_store::StoreError::ApprovalReplayed(message) => {
            ApiError::conflict("merge_approval_not_consumable", message)
        }
        hive_store::StoreError::BudgetExceeded { dimension } => ApiError::conflict(
            "merge_budget_exceeded",
            format!("tool budget dimension `{dimension}` would be exceeded"),
        ),
        other => ApiError::store(other),
    }
}

/// Record a merge `node.tool_result` event and return a non-null `audit_error`
/// object only when the atomic audit write fails. The merge outcome itself is
/// reported truthfully by the caller; an audit failure must never turn a
/// completed merge/conflict into a 500.
fn record_merge_result(state: &AppState, approval: &ApprovalRecord, extra: Value) -> Option<Value> {
    if state
        .merge_audit_fail
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        return Some(json!({
            "code": "merge_audit_failed",
            "message": "injected merge result audit failure",
        }));
    }
    match emit_merge_tool_event(state, approval, EventKind::NodeToolResult, extra) {
        Ok(_) => None,
        Err(error) => Some(json!({ "code": error.code, "message": error.message })),
    }
}

fn execute_merge_approval(state: &AppState, approval: &ApprovalRecord) -> Result<Value, ApiError> {
    let args = match parse_merge_approval_args(approval) {
        Ok(args) => args,
        Err(message) => return Ok(merge_failure("merge_approval_invalid", message)),
    };
    let _gate = MERGE_EXECUTION_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let node = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.get_node(approval.node_id).map_err(ApiError::store)?
    };
    let Some(node) = node else {
        return Ok(merge_failure(
            "merge_node_not_found",
            format!("node {} no longer exists", approval.node_id),
        ));
    };
    if node.attempt_no != approval.attempt_no {
        return Ok(merge_failure(
            "merge_attempt_drift",
            format!(
                "node attempt moved from {} to {}; request a new merge approval",
                approval.attempt_no.get(),
                node.attempt_no.get()
            ),
        ));
    }
    if let Some(lease_token) = node.lease_token.as_ref() {
        if lease_token != &approval.lease_token {
            return Ok(merge_failure(
                "merge_lease_drift",
                "node lease changed since the merge approval was created",
            ));
        }
    }
    if args.target_ref != "HEAD" {
        return Ok(merge_failure(
            "merge_target_unsupported",
            format!(
                "target_ref `{}` is not supported; only HEAD",
                args.target_ref
            ),
        ));
    }
    let Some(root) = state.workspace_root.as_deref() else {
        return Ok(merge_failure(
            "worktrees_unavailable",
            "workspace root is not configured",
        ));
    };
    let manager = WorktreeManager::new(root.to_path_buf());
    let Some(handle) = manager
        .list()
        .map_err(workspace_error)?
        .into_iter()
        .find(|handle| manager.worktree_id(handle) == args.worktree_id)
    else {
        return Ok(merge_failure(
            "worktree_not_found",
            format!("worktree {}", args.worktree_id),
        ));
    };
    if handle.node_id != Some(approval.node_id) {
        return Ok(merge_failure(
            "merge_worktree_mismatch",
            "worktree is not owned by the approval node",
        ));
    }
    if handle.branch != args.branch {
        return Ok(merge_failure(
            "merge_branch_drift",
            format!(
                "worktree branch changed from `{}` to `{}`",
                args.branch, handle.branch
            ),
        ));
    }
    if manager.status(&handle).map_err(workspace_error)?.dirty {
        return Ok(merge_failure(
            "worktree_dirty",
            "worktree has uncommitted changes; commit or clean before merge",
        ));
    }
    let current_base = manager.base_revision(&handle).map_err(workspace_error)?;
    if current_base != args.base_revision {
        return Ok(merge_failure(
            "merge_base_drift",
            format!(
                "base revision moved from `{}` to `{}`; request a new merge approval",
                args.base_revision, current_base
            ),
        ));
    }

    let consumed = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.consume_approval(
            approval.approval_id,
            approval.tool_call_id,
            &approval.request_hash,
            approval.attempt_no,
            &approval.lease_token,
            hive_store::now_ms(),
        )
    };
    match consumed {
        Ok(_) => {}
        Err(hive_store::StoreError::ApprovalReplayed(message)) => {
            return Ok(merge_failure("merge_approval_replayed", message))
        }
        Err(hive_store::StoreError::ApprovalConflict(message)) => {
            return Ok(merge_failure("merge_approval_not_consumable", message))
        }
        Err(hive_store::StoreError::StaleExecution) => {
            return Ok(merge_failure(
                "merge_approval_stale",
                "approval no longer matches the node execution",
            ))
        }
        Err(error) => return Err(ApiError::store(error)),
    }

    if let Err(error) = emit_merge_tool_event(
        state,
        approval,
        EventKind::NodeToolCall,
        json!({
            "phase": "intent",
            "branch": &args.branch,
            "base_revision": &args.base_revision,
            "target_ref": &args.target_ref,
        }),
    ) {
        if error.code == "merge_approval_stale" || error.code == "merge_budget_exceeded" {
            return Ok(merge_failure(error.code, error.message));
        }
        return Err(error);
    }

    let outcome = manager.merge(
        &args.target_ref,
        &args.branch,
        &format!("merge: {} (approval {})", args.branch, approval.approval_id),
    );

    match outcome {
        Ok(MergeOutcome::Merged { commit }) => {
            let audit_error = record_merge_result(
                state,
                approval,
                json!({
                    "status": "ok",
                    "summary": format!("merged {} into HEAD at {}", args.branch, commit),
                }),
            );
            let mut value = json!({
                "status": "merged",
                "branch": args.branch,
                "target_ref": args.target_ref,
                "commit": commit,
            });
            if let Some(audit_error) = audit_error {
                value["audit_error"] = audit_error;
            }
            Ok(value)
        }
        Ok(MergeOutcome::Conflicts { paths }) => {
            let audit_error = record_merge_result(
                state,
                approval,
                json!({
                    "status": "conflict",
                    "code": "merge_conflict",
                    "paths": &paths,
                    "summary": format!("merge of {} conflicts on {} path(s)", args.branch, paths.len()),
                }),
            );
            let mut value = json!({ "status": "conflicts", "branch": args.branch, "paths": paths });
            if let Some(audit_error) = audit_error {
                value["audit_error"] = audit_error;
            }
            Ok(value)
        }
        Err(WorkspaceError::DirtyProjectRoot(path)) => {
            let message = format!("project root `{path}` is dirty; merge refused");
            let audit_error = record_merge_result(
                state,
                approval,
                json!({ "status": "error", "code": "project_root_dirty", "message": &message }),
            );
            let mut value = merge_failure("project_root_dirty", message);
            if let Some(audit_error) = audit_error {
                value["audit_error"] = audit_error;
            }
            Ok(value)
        }
        Err(error) => {
            let message = error.to_string();
            let audit_error = record_merge_result(
                state,
                approval,
                json!({ "status": "error", "code": "merge_failed", "message": &message }),
            );
            let mut value = merge_failure("merge_failed", message);
            if let Some(audit_error) = audit_error {
                value["audit_error"] = audit_error;
            }
            Ok(value)
        }
    }
}

pub async fn pause_mission(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let (mission, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let event = mission_event(mission_id, EventKind::MissionPaused, json!({}));
        store
            .pause_mission_and_emit(mission_id, &event, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    let observation = observe_mission(mission.state, false, false);
    let mut mission_value = mission_json(&mission, observation, Some(envelope.seq), 0)?;
    mission_value["last_seq"] = json!(envelope.seq);
    Ok(json_response(
        StatusCode::OK,
        json!({ "mission": mission_value, "last_seq": envelope.seq }),
    ))
}

pub async fn start_mission(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    state.start_mission(mission_id)?;
    let mission = state
        .store
        .lock()
        .map_err(|_| ApiError::store_lock())?
        .get_mission(mission_id)
        .map_err(ApiError::store)?
        .ok_or_else(|| ApiError::not_found("not_found", format!("mission {mission_id}")))?;
    let observation = observe_mission(mission.state, false, false);
    let mission_value = mission_json(&mission, observation, None, 0)?;
    Ok(json_response(
        StatusCode::ACCEPTED,
        json!({ "mission": mission_value }),
    ))
}

pub async fn resume_mission(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let (mission, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let event = mission_event(mission_id, EventKind::MissionResumed, json!({}));
        store
            .resume_mission_and_emit(mission_id, &event, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    let observation = observe_mission(mission.state, false, false);
    let mut mission_value = mission_json(&mission, observation, Some(envelope.seq), 0)?;
    mission_value["last_seq"] = json!(envelope.seq);
    Ok(json_response(
        StatusCode::OK,
        json!({ "mission": mission_value, "last_seq": envelope.seq }),
    ))
}

pub async fn cancel_mission(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    let (mission, envelopes) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let event = mission_event(
            mission_id,
            EventKind::MissionCancelled,
            json!({ "reason": "user_cancelled" }),
        );
        store
            .cancel_mission_cascade_and_emit(mission_id, &event, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    for envelope in &envelopes {
        state.broadcast(envelope);
    }
    state.cancel_mission_handle(mission_id);
    let last_seq = envelopes.last().map(|envelope| envelope.seq);
    let observation = observe_mission(mission.state, false, false);
    let mut mission_value = mission_json(&mission, observation, last_seq, 0)?;
    mission_value["last_seq"] = json!(last_seq);
    Ok(json_response(
        StatusCode::OK,
        json!({ "mission": mission_value, "last_seq": last_seq }),
    ))
}

pub async fn retry_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let node_id = parse_node_id(&id)?;
    // Fail closed before mutating the node: read the current state and refuse
    // to transition while the mission still has an active execution loop. The
    // active scheduler keeps node state in memory, so a node flipped to `ready`
    // here would otherwise never be picked up.
    let mission_id = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let node = store
            .get_node(node_id)
            .map_err(ApiError::store)?
            .ok_or_else(|| ApiError::not_found("not_found", format!("node {node_id}")))?;
        if node.state != NodeState::NeedsRecovery {
            return Err(ApiError::conflict(
                "node_not_retryable",
                format!("node {node_id} is {}, expected needs_recovery", node.state),
            ));
        }
        node.mission_id
    };
    {
        let missions = state.missions.lock().map_err(|_| ApiError::store_lock())?;
        if missions.contains_key(&mission_id) {
            return Err(ApiError::conflict(
                "mission_already_active",
                "mission execution loop is active; retry the node again once it finishes",
            ));
        }
    }
    let (node, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .retry_needs_recovery_and_emit(node_id, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    if let Err(error) = state.resume_mission_after_retry(node.mission_id) {
        eprintln!("mission restart after retry failed: {error}");
    }
    Ok(json_response(
        StatusCode::OK,
        json!({ "node": node_json(&node), "last_seq": envelope.seq }),
    ))
}

pub async fn abort_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let node_id = parse_node_id(&id)?;
    let node = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .abort_node(node_id, hive_store::now_ms())
            .map_err(ApiError::store)?
    };
    let last_seq = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.latest_seq().map_err(ApiError::store)?
    };
    Ok(json_response(
        StatusCode::OK,
        json!({ "node": node_json(&node), "last_seq": last_seq }),
    ))
}

pub async fn stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let mission_id = parse_mission_id(&id)?;
    {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        if store
            .get_mission(mission_id)
            .map_err(ApiError::store)?
            .is_none()
        {
            return Err(ApiError::not_found(
                "mission_not_found",
                format!("mission {mission_id}"),
            ));
        }
    }
    let rx = state.delta_tx.subscribe();
    let body_stream = crate::sse::delta_stream(rx, mission_id);
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from_stream(body_stream))
        .expect("valid sse response");
    Ok(response)
}

pub async fn get_artifact(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<ArtifactQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let artifact_id = parse_artifact_id(&id)?;
    let params = parse_query(query)?;
    let artifact = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store
            .get_artifact(artifact_id)
            .map_err(ApiError::store)?
            .ok_or_else(|| {
                ApiError::not_found("artifact_not_found", format!("artifact {artifact_id}"))
            })?
    };
    if params
        .download
        .as_deref()
        .is_some_and(|value| value == "1" || value == "true")
    {
        return artifact_download(&state, &artifact);
    }
    Ok(json_response(StatusCode::OK, artifact_meta_json(&artifact)))
}

pub async fn list_routines(State(state): State<AppState>) -> Result<Response, ApiError> {
    let routines = {
        let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        store.list_routines().map_err(ApiError::store)?
    };
    let items: Vec<Value> = routines.iter().map(routine_json).collect();
    Ok(json_response(StatusCode::OK, json!({ "routines": items })))
}

pub async fn create_routine(
    State(state): State<AppState>,
    body: Body,
) -> Result<Response, ApiError> {
    let payload: CreateRoutineBody = json_body(body).await?;
    let name = payload.name.trim().to_owned();
    let goal = payload.goal.trim().to_owned();
    let schedule = payload.schedule.trim().to_owned();
    if name.is_empty() || name.len() > 16 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "name must be 1..=16 KiB after trim",
        ));
    }
    if goal.is_empty() || goal.len() > 16 * 1024 {
        return Err(ApiError::bad_request(
            "invalid_request",
            "goal must be 1..=16 KiB after trim",
        ));
    }
    let timezone = payload
        .timezone
        .unwrap_or_else(|| hive_store::DEFAULT_TIMEZONE.to_owned());
    let record = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let now = hive_store::now_ms();
        store
            .create_routine(&name, &goal, &schedule, &timezone, now)
            .map_err(ApiError::store)?
    };
    Ok(json_response(
        StatusCode::CREATED,
        json!({ "routine": routine_json(&record) }),
    ))
}

pub async fn update_routine(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Body,
) -> Result<Response, ApiError> {
    let routine_id = parse_routine_id(&id)?;
    let payload: UpdateRoutineBody = json_body(body).await?;
    if payload.enabled.is_none() && payload.schedule.is_none() {
        return Err(ApiError::bad_request(
            "invalid_request",
            "provide enabled and/or schedule",
        ));
    }
    let schedule = payload.schedule.as_deref().map(str::trim);
    let (record, envelope) = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let now = hive_store::now_ms();
        store
            .update_routine(routine_id, payload.enabled, schedule, now)
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    Ok(json_response(
        StatusCode::OK,
        json!({ "routine": routine_json(&record), "last_seq": envelope.seq }),
    ))
}

pub async fn delete_routine(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let routine_id = parse_routine_id(&id)?;
    let envelope = {
        let mut store = state.store.lock().map_err(|_| ApiError::store_lock())?;
        let now = hive_store::now_ms();
        store
            .delete_routine(routine_id, now)
            .map_err(ApiError::store)?
    };
    state.broadcast(&envelope);
    Ok(json_response(
        StatusCode::OK,
        json!({
            "deleted": routine_id.to_string(),
            "last_seq": envelope.seq,
        }),
    ))
}

fn config_json(state: &AppState) -> Value {
    json!({
        "mode": state.mode,
        "host": state.host,
        "port": state.port,
        "authentication_required": state.authentication_required(),
        "model_catalog_ready": !state.catalog.is_empty(),
        "approver_identity": "unauthenticated_local_console",
    })
}

fn mission_list_json(item: &MissionListRecord) -> Result<Value, ApiError> {
    let runnable = false;
    let pending = item.pending_approvals > 0;
    let observation = observe_mission(item.mission.state, runnable, pending);
    let mut value = mission_json(
        &item.mission,
        observation,
        item.last_seq,
        item.pending_approvals,
    )?;
    value["pending_approvals"] = json!(item.pending_approvals);
    Ok(value)
}

fn mission_json(
    mission: &MissionRecord,
    observation: hive_types::MissionObservation,
    last_seq: Option<u64>,
    pending_approvals: u64,
) -> Result<Value, ApiError> {
    Ok(json!({
        "id": mission.mission_id.to_string(),
        "state": mission.state.as_str(),
        "observation": observation.as_str(),
        "title": mission.title,
        "goal": mission.goal,
        "created_at": hive_store::rfc3339_from_ms(mission.created_at_ms),
        "updated_at": hive_store::rfc3339_from_ms(mission.updated_at_ms),
        "last_seq": last_seq,
        "pending_approvals": pending_approvals,
    }))
}

fn run_json(run: &RunRecord) -> Value {
    json!({
        "id": run.run_id.to_string(),
        "mission_id": run.mission_id.to_string(),
        "state": run.state.as_str(),
        "created_at": hive_store::rfc3339_from_ms(run.created_at_ms),
        "updated_at": hive_store::rfc3339_from_ms(run.updated_at_ms),
    })
}

fn node_json(node: &NodeRecord) -> Value {
    json!({
        "id": node.node_id.to_string(),
        "mission_id": node.mission_id.to_string(),
        "run_id": node.run_id.to_string(),
        "state": node.state.as_str(),
        "attempt_no": node.attempt_no.get(),
        "retry_budget": node.retry_budget,
        "lease_owner": node.lease_owner,
        "created_at": hive_store::rfc3339_from_ms(node.created_at_ms),
        "updated_at": hive_store::rfc3339_from_ms(node.updated_at_ms),
    })
}

fn node_json_with_deps(
    node: &NodeRecord,
    dependencies: &std::collections::HashMap<String, Vec<String>>,
) -> Value {
    let mut value = node_json(node);
    value["deps"] = json!(dependencies
        .get(&node.node_id.to_string())
        .cloned()
        .unwrap_or_default());
    value
}

fn routine_json(routine: &RoutineRecord) -> Value {
    json!({
        "routine_id": routine.routine_id.to_string(),
        "name": routine.name,
        "goal": routine.goal,
        "schedule": routine.schedule,
        "enabled": routine.enabled,
        "timezone": routine.timezone,
        "last_run_ms": routine.last_run_ms,
        "next_run_ms": routine.next_run_ms,
        "created_at_ms": routine.created_at_ms,
    })
}

fn approval_json(approval: &ApprovalRecord) -> Result<Value, ApiError> {
    Ok(json!({
        "id": approval.approval_id.to_string(),
        "mission_id": approval.mission_id.to_string(),
        "run_id": approval.run_id.map(|id| id.to_string()),
        "node_id": approval.node_id.to_string(),
        "session_id": approval.session_id.map(|id| id.to_string()),
        "tool_call_id": approval.tool_call_id.to_string(),
        "tool_name": approval.tool_name,
        "tool_version": approval.tool_version,
        "request_hash": approval.request_hash,
        "request_hash_prefix": approval.request_hash.chars().take(12).collect::<String>(),
        "arguments_preview": approval.arguments_preview,
        "policy_version": approval.policy_version,
        "attempt_no": approval.attempt_no.get(),
        "state": approval.state.as_str(),
        "expires_at": hive_store::rfc3339_from_ms(approval.expires_at_ms),
        "created_at": hive_store::rfc3339_from_ms(approval.created_at_ms),
        "decided_at": approval.decided_at_ms.map(hive_store::rfc3339_from_ms),
        "decided_by": approval.decided_by,
        "decision_note": approval.decision_note,
        "consumed_at_ms": approval.consumed_at_ms,
    }))
}

fn artifact_meta_json(artifact: &ArtifactRecord) -> Value {
    json!({
        "id": artifact.artifact_id.to_string(),
        "mission_id": artifact.mission_id.to_string(),
        "node_id": artifact.node_id.map(|id| id.to_string()),
        "tool_call_id": artifact.tool_call_id.map(|id| id.to_string()),
        "path": artifact.path,
        "sha256": artifact.sha256,
        "size_bytes": artifact.size_bytes,
        "created_at": hive_store::rfc3339_from_ms(artifact.created_at_ms),
    })
}

fn envelope_json(envelope: &hive_types::EventEnvelope) -> Value {
    serde_json::to_value(envelope).unwrap_or(Value::Null)
}

fn transcript_turn_json(turn: &TranscriptTurn) -> Value {
    json!({
        "turn_id": turn.turn_id.to_string(),
        "session_id": turn.session_id.to_string(),
        "node_id": turn.node_id.to_string(),
        "attempt_no": turn.attempt_no.get(),
        "turn_index": turn.turn_index,
        "role": turn.role,
        "model": turn.model,
        "state": turn.state.as_str(),
        "finish_reason": turn.finish_reason,
        "tool_call_count": turn.tool_call_count,
        "created_at_ms": turn.created_at_ms,
        "messages": turn
            .messages
            .iter()
            .map(transcript_message_json)
            .collect::<Vec<_>>(),
    })
}

fn transcript_message_json(message: &TranscriptMessage) -> Value {
    let content = match message.role {
        AgentMessageRole::Tool => message.content.as_deref().map(redact_tool_text),
        AgentMessageRole::Assistant => message.content.clone(),
    };
    let arguments = message.arguments.as_deref().map(redact_tool_text);
    json!({
        "index": message.index,
        "kind": message.kind.as_str(),
        "role": message.role.as_str(),
        "content": content,
        "arguments": arguments,
        "tool_call_id": message.tool_call_id.map(|id| id.to_string()),
        "tool_name": message.tool_name,
        "created_at_ms": message.created_at_ms,
    })
}

fn user_transcript_message_json(message: &UserTranscriptMessage) -> Value {
    json!({
        "seq": message.seq,
        "mission_id": message.mission_id.to_string(),
        "created_at": message.created_at,
        "content": message.content,
    })
}

const TRANSCRIPT_TOOL_CONTENT_CHARS: usize = 512;
const SENSITIVE_KEYS: &[&str] = &[
    "api_key",
    "api-key",
    "token",
    "authorization",
    "cookie",
    "secret",
    "password",
];

fn redact_tool_text(text: &str) -> String {
    mask_secrets(text)
        .chars()
        .take(TRANSCRIPT_TOOL_CONTENT_CHARS)
        .collect()
}

fn mask_secrets(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let mut masked = false;
        for key in SENSITIVE_KEYS {
            let key_len = key.chars().count();
            if i + key_len <= chars.len() {
                let window: String = lower[i..i + key_len].iter().collect();
                if window == *key {
                    let mut j = i + key_len;
                    while j < chars.len() && matches!(chars[j], ' ' | '\t' | '"' | '\'') {
                        j += 1;
                    }
                    if j < chars.len() && matches!(chars[j], '=' | ':') {
                        out.push_str("<redacted>");
                        j += 1;
                        while j < chars.len() && matches!(chars[j], ' ' | '\t' | '"' | '\'') {
                            j += 1;
                        }
                        while j < chars.len()
                            && !matches!(chars[j], ',' | '"' | '\'' | '\n' | '\r' | '}')
                        {
                            j += 1;
                        }
                        i = j;
                        masked = true;
                        break;
                    }
                }
            }
        }
        if !masked {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn model_capability_json(model: &ModelCapabilities) -> Value {
    json!({
        "id": model.id,
        "display_name": model.display_name,
        "owned_by": model.owned_by,
        "tool_call": model.tool_call,
        "reasoning": model.reasoning,
        "context_length": model.context_length,
        "max_output_tokens": model.max_output_tokens,
        "reasoning_levels": model.reasoning_levels,
        "supported_parameters": model.supported_parameters,
        "pricing": model.pricing,
        "kind": model.kind,
    })
}

fn node_runnable(node: &NodeRecord) -> bool {
    matches!(
        node.state,
        NodeState::Pending
            | NodeState::Ready
            | NodeState::Leased
            | NodeState::Running
            | NodeState::RetryReady
    )
}

fn parse_mission_id(value: &str) -> Result<MissionId, ApiError> {
    MissionId::parse(value)
        .map_err(|_| ApiError::bad_request("invalid_id", format!("invalid mission id `{value}`")))
}

fn parse_node_id(value: &str) -> Result<NodeId, ApiError> {
    NodeId::parse(value)
        .map_err(|_| ApiError::bad_request("invalid_id", format!("invalid node id `{value}`")))
}

fn parse_approval_id(value: &str) -> Result<ApprovalId, ApiError> {
    ApprovalId::parse(value)
        .map_err(|_| ApiError::bad_request("invalid_id", format!("invalid approval id `{value}`")))
}

fn parse_artifact_id(value: &str) -> Result<ArtifactId, ApiError> {
    ArtifactId::parse(value)
        .map_err(|_| ApiError::bad_request("invalid_id", format!("invalid artifact id `{value}`")))
}

fn parse_routine_id(value: &str) -> Result<RoutineId, ApiError> {
    RoutineId::parse(value)
        .map_err(|_| ApiError::bad_request("invalid_id", format!("invalid routine id `{value}`")))
}

fn workspace_root(state: &AppState) -> Result<&FsPath, ApiError> {
    state.workspace_root.as_deref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "worktrees_unavailable",
            "workspace root is not configured",
        )
    })
}

fn find_worktree_in(
    manager: &WorktreeManager,
    id: &str,
) -> Result<hive_workspace::WorktreeHandle, ApiError> {
    manager
        .list()
        .map_err(workspace_error)?
        .into_iter()
        .find(|handle| manager.worktree_id(handle) == id)
        .ok_or_else(|| ApiError::not_found("worktree_not_found", format!("worktree {id}")))
}

fn join_error(error: tokio::task::JoinError) -> ApiError {
    ApiError::internal(format!("blocking task failed: {error}"))
}

fn workspace_error(error: WorkspaceError) -> ApiError {
    match error {
        WorkspaceError::PathOutsideBaseDir { path } => ApiError::bad_request(
            "path_out_of_scope",
            format!("path escapes the worktree root: {path}"),
        ),
        WorkspaceError::ProjectRootAsWorktree(path) => ApiError::bad_request(
            "path_out_of_scope",
            format!("refusing to treat `{path}` as a worktree"),
        ),
        WorkspaceError::Git { message } => ApiError::bad_request("worktree_git_error", message),
        WorkspaceError::InvalidBase(value) => ApiError::bad_request(
            "invalid_base",
            format!("cannot resolve base revision `{value}`"),
        ),
        other => ApiError::internal(other.to_string()),
    }
}

fn truncate_diff_patch(patch: &str) -> (String, bool) {
    const DIFF_PATCH_LIMIT: usize = 64 * 1024;
    if patch.len() <= DIFF_PATCH_LIMIT {
        return (patch.to_owned(), false);
    }
    let mut end = DIFF_PATCH_LIMIT;
    while !patch.is_char_boundary(end) {
        end -= 1;
    }
    (patch[..end].to_owned(), true)
}

fn merge_request_hash(worktree_id: &str, branch: &str, base_revision: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in format!("git.merge\0{worktree_id}\0{branch}\0{base_revision}").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn is_diffable_tool(tool_name: &str) -> bool {
    tool_name == "fs.write" || tool_name.starts_with("git.")
}

fn approval_diff(
    workspace_root: Option<&FsPath>,
    sandbox_dir: Option<&FsPath>,
    approval: &ApprovalRecord,
    arguments: Option<&str>,
) -> Value {
    if !is_diffable_tool(&approval.tool_name) {
        return Value::Null;
    }
    let arguments = arguments
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .or_else(|| serde_json::from_str::<Value>(&approval.arguments_preview).ok());
    match approval.tool_name.as_str() {
        "fs.write" => {
            let Some(root) = sandbox_dir.or(workspace_root) else {
                return Value::Null;
            };
            fs_write_diff(root, arguments.as_ref())
        }
        name if name.starts_with("git.") => {
            let Some(root) = workspace_root else {
                return Value::Null;
            };
            worktree_approval_diff(root, arguments.as_ref())
        }
        _ => Value::Null,
    }
}

fn worktree_approval_diff(root: &FsPath, arguments: Option<&Value>) -> Value {
    let Some(arguments) = arguments else {
        return Value::Null;
    };
    let Some(worktree_id) = arguments.get("worktree_id").and_then(Value::as_str) else {
        return Value::Null;
    };
    let Ok(node_id) = NodeId::parse(worktree_id) else {
        return Value::Null;
    };
    let manager = WorktreeManager::new(root.to_path_buf());
    let Ok(Some(handle)) = manager.find(node_id) else {
        return Value::Null;
    };
    let base = arguments
        .get("base_revision")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| manager.base_revision(&handle).ok());
    let Some(base) = base else {
        return Value::Null;
    };
    match manager.diff(&handle, &base, None) {
        Ok(diff) => json!({
            "path": diff.path,
            "base": diff.base,
            "patch": truncate_diff_patch(&diff.patch).0,
            "stats": {
                "additions": diff.additions,
                "deletions": diff.deletions,
            },
        }),
        Err(_) => Value::Null,
    }
}

fn fs_write_diff(root: &FsPath, arguments: Option<&Value>) -> Value {
    let Some(arguments) = arguments else {
        return Value::Null;
    };
    let Some(path) = arguments.get("path").and_then(Value::as_str) else {
        return Value::Null;
    };
    let Some(content) = arguments.get("content").and_then(Value::as_str) else {
        return Value::Null;
    };
    let Ok(resolved) = hive_workspace::resolve_relative(root, FsPath::new(path)) else {
        return Value::Null;
    };
    let old = std::fs::read_to_string(&resolved).unwrap_or_default();
    let old_lines = split_lines(&old);
    let new_lines = split_lines(content);
    let ops = lcs_ops(&old_lines, &new_lines);
    let additions = ops.iter().filter(|op| **op == DiffOp::Insert).count();
    let deletions = ops.iter().filter(|op| **op == DiffOp::Delete).count();
    let patch = build_unified_patch(path, &old_lines, &new_lines, &ops);
    json!({
        "path": path,
        "base": "",
        "patch": patch,
        "stats": {
            "additions": additions,
            "deletions": deletions,
        },
    })
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffOp {
    Equal,
    Delete,
    Insert,
}

fn lcs_ops(old: &[String], new: &[String]) -> Vec<DiffOp> {
    let n = old.len();
    let m = new.len();
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n.saturating_mul(m) > 1_000_000 {
        let mut ops = Vec::with_capacity(n + m);
        ops.extend(std::iter::repeat(DiffOp::Delete).take(n));
        ops.extend(std::iter::repeat(DiffOp::Insert).take(m));
        return ops;
    }
    let mut table = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if old[i] == new[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            ops.push(DiffOp::Equal);
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            ops.push(DiffOp::Delete);
            i += 1;
        } else {
            ops.push(DiffOp::Insert);
            j += 1;
        }
    }
    while i < n {
        ops.push(DiffOp::Delete);
        i += 1;
    }
    while j < m {
        ops.push(DiffOp::Insert);
        j += 1;
    }
    ops
}

fn build_unified_patch(path: &str, old: &[String], new: &[String], ops: &[DiffOp]) -> String {
    let additions = ops.iter().filter(|op| **op == DiffOp::Insert).count();
    let deletions = ops.iter().filter(|op| **op == DiffOp::Delete).count();
    if additions == 0 && deletions == 0 {
        return String::new();
    }
    let old_count = deletions + ops.iter().filter(|op| **op == DiffOp::Equal).count();
    let new_count = additions + ops.iter().filter(|op| **op == DiffOp::Equal).count();
    let mut patch = format!("--- a/{path}\n+++ b/{path}\n@@ -1,{old_count} +1,{new_count} @@\n");
    let (mut old_i, mut new_i) = (0_usize, 0_usize);
    for op in ops {
        match op {
            DiffOp::Equal => {
                patch.push(' ');
                patch.push_str(&old[old_i]);
                old_i += 1;
                new_i += 1;
            }
            DiffOp::Delete => {
                patch.push('-');
                patch.push_str(&old[old_i]);
                old_i += 1;
            }
            DiffOp::Insert => {
                patch.push('+');
                patch.push_str(&new[new_i]);
                new_i += 1;
            }
        }
        patch.push('\n');
    }
    patch
}

fn mission_event(mission_id: MissionId, kind: EventKind, payload: Value) -> EventInput {
    EventInput {
        event_id: EventId::new(),
        kind,
        mission_id,
        run_id: None,
        node_id: None,
        session_id: None,
        attempt_no: None,
        trace_id: None,
        payload,
    }
}

fn parse_cursor(value: &str) -> Result<u64, ApiError> {
    let seq: u64 = value
        .parse()
        .map_err(|_| ApiError::bad_request("invalid_seq", "cursor must be an integer"))?;
    if seq > hive_store::MAX_SEQ {
        return Err(ApiError::bad_request(
            "invalid_seq",
            "cursor exceeds 2^53-1",
        ));
    }
    Ok(seq)
}

fn parse_query<T: DeserializeOwned>(
    query: Result<Query<T>, QueryRejection>,
) -> Result<T, ApiError> {
    match query {
        Ok(query) => Ok(query.0),
        Err(error) => {
            let text = error.to_string();
            let code = if text.contains("unknown field") {
                "unknown_parameter"
            } else {
                "invalid_request"
            };
            Err(ApiError::bad_request(code, text))
        }
    }
}

async fn json_body<T: DeserializeOwned>(body: Body) -> Result<T, ApiError> {
    let bytes = axum::body::to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "body exceeds 64 KiB",
            )
        })?;
    serde_json::from_slice::<T>(&bytes)
        .map_err(|_| ApiError::bad_request("invalid_request", "request body is not valid JSON"))
}

fn artifact_download(_state: &AppState, artifact: &ArtifactRecord) -> Result<Response, ApiError> {
    let root = match std::fs::canonicalize(std::env::current_dir().unwrap_or_default()) {
        Ok(root) => root,
        Err(_) => {
            return Err(ApiError::not_found(
                "artifact_missing",
                "cannot resolve workspace root",
            ))
        }
    };
    let candidate = root.join(&artifact.path);
    let canonical = match std::fs::canonicalize(&candidate) {
        Ok(path) => path,
        Err(_) => {
            return Err(ApiError::new(
                StatusCode::GONE,
                "artifact_missing",
                "artifact file is missing",
            ))
        }
    };
    if !canonical.starts_with(&root) {
        return Err(ApiError::not_found(
            "artifact_not_found",
            "artifact path escapes workspace root",
        ));
    }
    let metadata = match std::fs::metadata(&canonical) {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => {
            return Err(ApiError::not_found(
                "artifact_missing",
                "artifact is not a regular file",
            ))
        }
    };
    let bytes = match std::fs::read(&canonical) {
        Ok(bytes) => bytes,
        Err(_) => {
            return Err(ApiError::not_found(
                "artifact_missing",
                "artifact file could not be read",
            ))
        }
    };
    let _ = metadata;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", artifact.path),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .expect("valid artifact response"))
}
