use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hive_agent::WorkerAgentExecutor;
use hive_llm::{ChatTransport, Gateway, HttpResponse, LlmError, RetryPolicy};
use hive_planner::{plan_from_payload, plan_goal, PlannerInput, PlannerPolicy};
use hive_runtime::{AgentDelta, ExecOutcome, NodeExecutor, ThreadedExecutor};
use hive_store::{
    MissionDegradationInput, MissionPlanInput, MissionPlanNode, MissionUsageInput, Store,
    StoreError,
};
use hive_tools::ToolDispatcher;
use hive_types::{CancellationToken, EventKind, MissionId, NodeState, RunId};
use tokio::sync::Semaphore;

use crate::error::ApiError;
use crate::state::AppState;

pub const DEFAULT_GLOBAL_MAX_PARALLEL: usize = 4;

#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    pub model: String,
    pub planner_reasoning_effort: String,
    pub max_parallel: usize,
    pub global_max_parallel: usize,
    pub retry_budget: u32,
    pub retry_policy: RetryPolicy,
    pub sandbox_dir: PathBuf,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            model: String::new(),
            planner_reasoning_effort: "max".to_owned(),
            max_parallel: 2,
            global_max_parallel: DEFAULT_GLOBAL_MAX_PARALLEL,
            retry_budget: 3,
            retry_policy: RetryPolicy::default(),
            sandbox_dir: PathBuf::from("sandbox"),
        }
    }
}

#[derive(Debug)]
pub(crate) struct MissionHandle {
    pub(crate) cancel: CancellationToken,
}

pub(crate) struct ServerTransport {
    inner: Arc<dyn ChatTransport + Send + Sync>,
}

impl ChatTransport for ServerTransport {
    fn send(&self, request: &hive_llm::ChatRequest) -> Result<HttpResponse, LlmError> {
        self.inner.send(request)
    }

    fn supports_streaming(&self) -> bool {
        self.inner.supports_streaming()
    }

    fn stream(
        &self,
        request: &hive_llm::ChatRequest,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), LlmError>,
    ) -> Result<(), LlmError> {
        self.inner.stream(request, sink)
    }
}

struct GlobalNodeExecutor<T: ChatTransport> {
    inner: WorkerAgentExecutor<T>,
    slots: Arc<Semaphore>,
}

impl<T: ChatTransport> NodeExecutor for GlobalNodeExecutor<T> {
    fn execute(
        &mut self,
        node: &hive_runtime::PlanNode,
        lease: &hive_store::LeaseGuard,
        cancel: &CancellationToken,
    ) -> ExecOutcome {
        let permit = loop {
            match self.slots.clone().try_acquire_owned() {
                Ok(permit) => break permit,
                Err(_) => {
                    if cancel.is_cancelled() {
                        return ExecOutcome::Cancelled;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        };
        let _permit = permit;
        self.inner.execute(node, lease, cancel)
    }
}

pub(crate) fn spawn_mission(
    state: AppState,
    mission_id: MissionId,
    run_id: Option<RunId>,
    recovery: bool,
) -> Result<(), ApiError> {
    let handle = MissionHandle {
        cancel: CancellationToken::new(),
    };
    let registry = state.missions.clone();
    {
        let mut missions = registry.lock().expect("mission registry");
        if missions.contains_key(&mission_id) {
            return Err(ApiError::conflict(
                "mission_already_active",
                "mission is already active",
            ));
        }
        missions.insert(mission_id, Arc::new(handle));
    }
    let registry_for_cleanup = registry.clone();
    tokio::task::spawn_blocking(move || {
        let result = run_mission(&state, mission_id, run_id, recovery);
        if let Err(error) = result {
            eprintln!("mission {mission_id} runtime failed: {error}");
        }
        let mut missions = registry_for_cleanup.lock().expect("mission registry");
        missions.remove(&mission_id);
    });
    Ok(())
}

fn run_mission(
    state: &AppState,
    mission_id: MissionId,
    run_id: Option<RunId>,
    recovery: bool,
) -> Result<(), ApiError> {
    let db_path = state
        .db_path
        .clone()
        .ok_or_else(|| ApiError::internal("mission runtime database is unavailable"))?;
    let config = state
        .runtime_config
        .clone()
        .ok_or_else(|| ApiError::internal("mission runtime is unavailable"))?;
    let transport = state
        .transport
        .clone()
        .ok_or_else(|| ApiError::internal("model transport is unavailable"))?;
    let store = Store::open(&db_path).map_err(ApiError::store)?;
    let mut next_run = match run_id {
        Some(run_id) => run_id,
        None => active_run_id(&store, mission_id)?,
    };
    loop {
        match execute_run(
            state, mission_id, next_run, recovery, &db_path, &config, &transport,
        )? {
            Some(run_id) => next_run = run_id,
            None => return Ok(()),
        }
    }
}

fn execute_run(
    state: &AppState,
    mission_id: MissionId,
    run_id: RunId,
    recovery: bool,
    db_path: &std::path::Path,
    config: &RuntimeConfig,
    transport: &Arc<dyn ChatTransport + Send + Sync>,
) -> Result<Option<RunId>, ApiError> {
    let gateway = state.model_gateway(Gateway::with_policy(
        ServerTransport {
            inner: Arc::clone(transport),
        },
        config.retry_policy,
    ));
    let mut store = Store::open(db_path).map_err(ApiError::store)?;
    let mission = store
        .get_mission(mission_id)
        .map_err(ApiError::store)?
        .ok_or_else(|| ApiError::not_found("not_found", format!("mission {mission_id}")))?;
    if mission.state.is_terminal() {
        return Ok(None);
    }
    let events = store
        .read_all_events()
        .map_err(ApiError::store)?
        .into_iter()
        .filter(|event| event.mission_id == mission_id)
        .collect::<Vec<_>>();
    let plan_event = events
        .iter()
        .rev()
        .filter(|event| {
            event.run_id == Some(run_id)
                && matches!(event.kind, EventKind::PlanCreated | EventKind::PlanRevised)
        })
        .next();
    let plan = if let Some(event) = plan_event {
        match plan_from_payload(mission_id, run_id, &event.payload) {
            Ok(plan) => Some(plan),
            Err(_) => {
                fail_mission(state, mission_id, "plan_steps_missing");
                return Ok(None);
            }
        }
    } else {
        None
    };

    let plan = match plan {
        Some(plan) => {
            let (_, _, envelopes) = store
                .resume_planned_mission(mission_id, run_id, hive_store::now_ms())
                .map_err(ApiError::store)?;
            for envelope in envelopes {
                state.broadcast(&envelope);
            }
            plan
        }
        None => {
            if recovery && mission.state != hive_types::MissionState::Planning {
                fail_mission(state, mission_id, "plan_steps_missing");
                return Ok(None);
            }
            let input = planner_input(&events);
            let policy = PlannerPolicy {
                model: if config.model.trim().is_empty() {
                    "qoder-cn/hmodel".to_owned()
                } else {
                    config.model.clone()
                },
                reasoning_effort: config.planner_reasoning_effort.clone(),
                workspace_root: Some(config.sandbox_dir.to_string_lossy().into_owned()),
                retry_budget: config.retry_budget,
            };
            if !state.catalog.contains(&policy.model)
                || !state
                    .catalog
                    .supports_reasoning_level(&policy.model, &policy.reasoning_effort)
            {
                fail_mission(state, mission_id, "model_catalog_unavailable");
                return Ok(None);
            }
            let outcome = match plan_goal(&gateway, mission_id, run_id, &input, &policy) {
                Ok(outcome) => outcome,
                Err(_) => {
                    fail_mission(state, mission_id, "planner_failed");
                    return Ok(None);
                }
            };
            let degradation = outcome
                .degradation
                .as_ref()
                .map(|value| MissionDegradationInput {
                    reason: value.reason.as_str().to_owned(),
                    fallback: value.fallback.clone(),
                });
            let steps = serde_json::to_value(&outcome.steps)
                .map_err(|error| ApiError::internal(error.to_string()))?;
            let plan_input = MissionPlanInput {
                plan_id: outcome.plan.plan_id.clone(),
                nodes: outcome
                    .plan
                    .nodes
                    .iter()
                    .map(|node| MissionPlanNode {
                        node_id: node.node_id,
                        deps: node.deps.clone(),
                        retry_budget: node.retry_budget,
                    })
                    .collect(),
                steps,
                usage: MissionUsageInput {
                    prompt_tokens: outcome.usage.prompt_tokens,
                    completion_tokens: outcome.usage.completion_tokens,
                    total_tokens: outcome.usage.total_tokens,
                    requests: outcome.usage.requests,
                },
                degradation,
            };
            match store.install_mission_plan(mission_id, run_id, &plan_input, hive_store::now_ms())
            {
                Ok((_, _, envelopes)) => {
                    for envelope in envelopes {
                        state.broadcast(&envelope);
                    }
                }
                Err(StoreError::BudgetExceeded { .. }) => {
                    fail_mission(state, mission_id, "budget_exceeded");
                    return Ok(None);
                }
                Err(error) => return Err(ApiError::store(error)),
            }
            outcome.plan
        }
    };

    let current = store
        .get_mission(mission_id)
        .map_err(ApiError::store)?
        .expect("mission exists");
    if current.state.is_terminal() {
        return Ok(None);
    }
    std::fs::create_dir_all(&config.sandbox_dir)
        .map_err(|error| ApiError::internal(format!("sandbox setup failed: {error}")))?;
    let tools = Arc::new(
        ToolDispatcher::with_default_root(&config.sandbox_dir)
            .map_err(|error| ApiError::internal(format!("tool setup failed: {error}")))?,
    );
    let gateway = Arc::new(gateway);
    let delta_state = state.clone();
    let sink: Arc<dyn Fn(AgentDelta) + Send + Sync> =
        Arc::new(move |delta| delta_state.publish_delta(&delta));
    let mut worker_factory =
        WorkerAgentExecutor::factory_with_sink(Arc::clone(&tools), Arc::clone(&gateway), sink);
    let slots = state.node_slots.clone();
    let factory = move |worker_store| GlobalNodeExecutor {
        inner: worker_factory(worker_store),
        slots: Arc::clone(&slots),
    };
    let paused = || {
        state
            .store
            .lock()
            .ok()
            .and_then(|store| store.get_mission(mission_id).ok().flatten())
            .is_some_and(|mission| mission.state == hive_types::MissionState::Paused)
    };
    let cancel = state
        .missions
        .lock()
        .ok()
        .and_then(|missions| {
            missions
                .get(&mission_id)
                .map(|handle| handle.cancel.clone())
        })
        .unwrap_or_default();
    let max_parallel = config.max_parallel.min(config.global_max_parallel).max(1);
    let summary =
        ThreadedExecutor::run_with_control(db_path, &plan, max_parallel, &cancel, &paused, factory)
            .map_err(|error| ApiError::internal(format!("executor failed: {error}")))?;

    let mut store = Store::open(&db_path).map_err(ApiError::store)?;
    let mission = store
        .get_mission(mission_id)
        .map_err(ApiError::store)?
        .expect("mission exists");
    if mission.state.is_terminal() {
        return Ok(None);
    }
    let nodes = store
        .get_mission_aggregate(mission_id)
        .map_err(ApiError::store)?
        .ok_or_else(|| ApiError::not_found("not_found", format!("mission {mission_id}")))?
        .nodes
        .into_iter()
        .filter(|node| node.run_id == run_id)
        .collect::<Vec<_>>();
    if !nodes.is_empty() && nodes.iter().all(|node| node.state.is_terminal()) {
        let succeeded = nodes.iter().all(|node| node.state == NodeState::Succeeded);
        let reason = (!succeeded).then_some("node_terminal_failure");
        let settlement = store
            .settle_run_and_emit(mission_id, run_id, succeeded, reason, hive_store::now_ms())
            .map_err(ApiError::store)?;
        if let Some(envelope) = settlement.envelope {
            state.broadcast(&envelope);
        }
        return Ok(settlement.next_run.map(|run| run.run_id));
    } else if summary.failed > 0 {
        eprintln!("mission {mission_id} paused for recovery after node failure");
    }
    Ok(None)
}

pub(crate) fn active_run_id(store: &Store, mission_id: MissionId) -> Result<RunId, ApiError> {
    let aggregate = store
        .get_mission_aggregate(mission_id)
        .map_err(ApiError::store)?
        .ok_or_else(|| ApiError::not_found("not_found", format!("mission {mission_id}")))?;
    aggregate
        .runs
        .into_iter()
        .filter(|run| !run.state.is_terminal())
        .max_by_key(|run| {
            let priority = match run.state {
                hive_types::RunState::Created => 0,
                hive_types::RunState::Planning
                | hive_types::RunState::Running
                | hive_types::RunState::Paused => 1,
                hive_types::RunState::Done
                | hive_types::RunState::Failed
                | hive_types::RunState::Cancelled => 2,
            };
            (priority, run.created_at_ms)
        })
        .map(|run| run.run_id)
        .ok_or_else(|| ApiError::conflict("conflict", "mission has no active run"))
}

fn planner_input(events: &[hive_types::EventEnvelope]) -> PlannerInput {
    let conversation = events
        .iter()
        .filter(|event| event.kind == EventKind::MessageUser)
        .filter_map(|event| {
            event
                .payload
                .get("content")
                .and_then(|value| value.as_str())
        })
        .map(str::to_owned)
        .collect();
    let prior = events
        .iter()
        .filter(|event| event.kind == EventKind::NodeSucceeded)
        .filter_map(|event| {
            event
                .payload
                .get("summary")
                .and_then(|value| value.as_str())
        })
        .map(str::to_owned)
        .collect();
    let goal = events
        .iter()
        .find(|event| event.kind == EventKind::MissionCreated)
        .and_then(|event| event.payload.get("goal"))
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    PlannerInput {
        goal,
        conversation,
        prior,
    }
}

fn fail_mission(state: &AppState, mission_id: MissionId, reason: &str) {
    let result = state.store.lock().map_err(|_| ()).and_then(|mut store| {
        let (_, envelopes) = store
            .fail_mission_and_emit(mission_id, reason, hive_store::now_ms())
            .map_err(|_| ())?;
        for envelope in envelopes {
            state.broadcast(&envelope);
        }
        Ok(())
    });
    if result.is_err() {
        eprintln!("failed to close mission {mission_id} after {reason}");
    }
}

pub(crate) fn dependencies(
    state: &AppState,
    mission_id: MissionId,
) -> Result<HashMap<String, Vec<String>>, ApiError> {
    let store = state.store.lock().map_err(|_| ApiError::store_lock())?;
    let events = store
        .read_all_events()
        .map_err(ApiError::store)?
        .into_iter()
        .filter(|event| event.mission_id == mission_id)
        .collect::<Vec<_>>();
    let mut out = HashMap::new();
    if let Some(event) = events.iter().rev().find(|event| {
        matches!(event.kind, EventKind::PlanCreated | EventKind::PlanRevised)
            && event.payload.get("steps").is_some()
    }) {
        if let Some(steps) = event
            .payload
            .get("steps")
            .and_then(|value| value.as_array())
        {
            for step in steps {
                let Some(node_id) = step.get("node_id").and_then(|value| value.as_str()) else {
                    continue;
                };
                let deps = step
                    .get("depends_on")
                    .and_then(|value| value.as_array())
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|value| value.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                out.insert(node_id.to_owned(), deps);
            }
        }
    }
    Ok(out)
}

pub(crate) fn start_error(error: StoreError) -> ApiError {
    match error {
        StoreError::Conflict(message) if message == "mission_already_active" => {
            ApiError::conflict("mission_already_active", "mission is already active")
        }
        other => ApiError::store(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_defaults_are_bounded() {
        let config = RuntimeConfig::default();
        assert_eq!(config.max_parallel, 2);
        assert_eq!(config.global_max_parallel, DEFAULT_GLOBAL_MAX_PARALLEL);
        assert_eq!(config.retry_budget, 3);
        assert_eq!(config.planner_reasoning_effort, "max");
    }

    #[test]
    fn start_conflict_has_stable_code() {
        let error = start_error(StoreError::Conflict("mission_already_active".to_owned()));
        assert_eq!(error.code, "mission_already_active");
    }
}
