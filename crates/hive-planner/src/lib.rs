//! Goal-to-DAG planning and the read-only Plan event projection used by
//! server recovery. The planner has no HTTP, SQLite or server-state dependency.

use hive_llm::{ChatRequest, ChatTransport, Gateway, Message, Usage};
use hive_runtime::{validate_plan, NodeSpec, Plan, PlanError, PlanNode};
use hive_types::{MissionId, NodeId, RunId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const MAX_STEPS: usize = 5;
pub const DEFAULT_RETRY_BUDGET: u32 = 3;
pub const ROLE_NAMES: [&str; 5] = ["scout", "builder", "scribe", "critic", "operator"];

const ROLE_PROMPTS: [&str; 5] = [
    "调查目标，列出可验证事实、约束和未知项。不要执行副作用。",
    "根据目标产出具体结果，优先使用已有上下文并保持改动可检查。",
    "将结果整理为清晰、完整且可复用的交付文本。",
    "独立检查结果是否满足目标，指出缺口并给出明确结论。",
    "处理追加要求或恢复场景，聚焦本次目标并给出可验证结果。",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannerInput {
    pub goal: String,
    pub conversation: Vec<String>,
    pub prior: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannerPolicy {
    pub model: String,
    pub reasoning_effort: String,
    pub workspace_root: Option<String>,
    pub retry_budget: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannerUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub requests: u64,
}

impl PlannerUsage {
    pub fn estimated(input_chars: usize, output_chars: usize) -> Self {
        let prompt_tokens = estimated_tokens(input_chars);
        let completion_tokens = estimated_tokens(output_chars);
        Self {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens.saturating_add(completion_tokens),
            requests: 1,
        }
    }

    fn from_usage(usage: Option<&Usage>) -> Self {
        match usage {
            Some(usage) => Self {
                prompt_tokens: u64::from(usage.prompt_tokens),
                completion_tokens: u64::from(usage.completion_tokens),
                total_tokens: u64::from(usage.total_tokens),
                requests: 1,
            },
            None => Self::default(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    pub node_id: NodeId,
    pub title: String,
    pub agent: String,
    pub model: String,
    pub objective: String,
    pub depends_on: Vec<NodeId>,
    pub retry_budget: u32,
    pub workspace_root: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DegradeReason {
    PlannerError,
    InvalidJson,
    InvalidPlan,
    BudgetExceeded,
}

impl DegradeReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlannerError => "planner_error",
            Self::InvalidJson => "invalid_json",
            Self::InvalidPlan => "invalid_plan",
            Self::BudgetExceeded => "budget_exceeded",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanDegradation {
    pub reason: DegradeReason,
    pub fallback: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannerOutcome {
    pub plan: Plan,
    pub steps: Vec<PlanStep>,
    pub usage: PlannerUsage,
    pub degradation: Option<PlanDegradation>,
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum PlannerError {
    #[error("invalid planner input: {0}")]
    InvalidInput(&'static str),
    #[error("invalid role `{0}`")]
    InvalidRole(String),
    #[error("step {index} has an invalid dependency {dependency}")]
    InvalidDependency { index: usize, dependency: usize },
    #[error("title must not be empty")]
    EmptyTitle,
    #[error("instruction must not be empty")]
    EmptyInstruction,
    #[error("plan must contain 1..={MAX_STEPS} steps")]
    StepCount,
    #[error(transparent)]
    Graph(#[from] PlanError),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelPlan {
    #[serde(default)]
    follow_up: bool,
    steps: Vec<ModelStep>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelStep {
    title: String,
    agent: String,
    instruction: String,
    #[serde(default)]
    depends_on: Vec<usize>,
}

/// Plan one Run. Model/protocol failures produce an explicit degraded Plan;
/// only an invalid fallback graph is returned as an error.
pub fn plan_goal<T: ChatTransport>(
    gateway: &Gateway<T>,
    mission_id: MissionId,
    run_id: RunId,
    input: &PlannerInput,
    policy: &PlannerPolicy,
) -> Result<PlannerOutcome, PlannerError> {
    validate_input(input, policy)?;
    let prompt = planner_prompt(input);
    let mut request = ChatRequest::new(
        policy.model.clone(),
        vec![
            Message::system(PLANNER_SYSTEM_PROMPT.to_owned()),
            Message::user(prompt.clone()),
        ],
    )
    .with_max_tokens(4000)
    .with_reasoning_effort(policy.reasoning_effort.clone());
    request.temperature = Some(0.2);

    match gateway.complete(&request) {
        Ok(response) => {
            let output = response.text().unwrap_or_default();
            let usage = PlannerUsage::from_usage(response.usage.as_ref());
            let usage = if usage.total_tokens == 0 {
                PlannerUsage::estimated(prompt.chars().count(), output.chars().count())
            } else {
                usage
            };
            match serde_json::from_str::<ModelPlan>(output.trim()) {
                Ok(model_plan) => {
                    let follow_up = model_plan.follow_up;
                    match build_plan(mission_id, run_id, model_plan.steps, policy, usage, None) {
                        Ok(outcome) => Ok(outcome),
                        Err(_) => fallback_plan(
                            mission_id,
                            run_id,
                            input,
                            policy,
                            usage,
                            DegradeReason::InvalidPlan,
                            follow_up,
                        ),
                    }
                }
                Err(_) => fallback_plan(
                    mission_id,
                    run_id,
                    input,
                    policy,
                    usage,
                    DegradeReason::InvalidJson,
                    false,
                ),
            }
        }
        Err(_) => fallback_plan(
            mission_id,
            run_id,
            input,
            policy,
            PlannerUsage::estimated(prompt.chars().count(), 0),
            DegradeReason::PlannerError,
            false,
        ),
    }
}

/// Rebuild the immutable DAG from the latest usable `steps[]` projection.
pub fn plan_from_payload(
    mission_id: MissionId,
    run_id: RunId,
    payload: &Value,
) -> Result<Plan, ReconstructionError> {
    let steps: Vec<PlanStep> = serde_json::from_value(
        payload
            .get("steps")
            .cloned()
            .ok_or(ReconstructionError::MissingSteps)?,
    )
    .map_err(|_| ReconstructionError::InvalidSteps)?;
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(ReconstructionError::InvalidSteps);
    }
    let plan_id = payload
        .get("plan_id")
        .and_then(Value::as_str)
        .ok_or(ReconstructionError::MissingPlanId)?
        .to_owned();
    if plan_id.trim().is_empty() {
        return Err(ReconstructionError::InvalidSteps);
    }
    let mut nodes = Vec::with_capacity(steps.len());
    for step in steps {
        if !ROLE_NAMES.contains(&step.agent.as_str()) {
            return Err(ReconstructionError::InvalidRole(step.agent));
        }
        if step.title.trim().is_empty()
            || step.objective.trim().is_empty()
            || step.model.trim().is_empty()
        {
            return Err(ReconstructionError::InvalidSteps);
        }
        let effort = default_effort(&step.agent).to_owned();
        let mut spec = NodeSpec::new(step.agent.clone(), step.model.clone())
            .with_objective(role_objective(&step.agent, &step.objective))
            .with_reasoning_effort(effort);
        if let Some(root) = &step.workspace_root {
            spec = spec.with_workspace_root(root.clone());
        }
        nodes.push(PlanNode {
            node_id: step.node_id,
            deps: step.depends_on.clone(),
            spec,
            retry_budget: step.retry_budget,
        });
    }
    let plan = Plan {
        plan_id,
        mission_id,
        run_id,
        nodes,
    };
    validate_plan(&plan).map_err(ReconstructionError::Graph)?;
    Ok(plan)
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum ReconstructionError {
    #[error("plan event has no steps[] projection")]
    MissingSteps,
    #[error("plan event steps[] is invalid")]
    InvalidSteps,
    #[error("plan event has no plan_id")]
    MissingPlanId,
    #[error("plan event contains invalid role `{0}`")]
    InvalidRole(String),
    #[error(transparent)]
    Graph(#[from] PlanError),
}

fn validate_input(input: &PlannerInput, policy: &PlannerPolicy) -> Result<(), PlannerError> {
    if input.goal.trim().is_empty() {
        return Err(PlannerError::InvalidInput("goal is empty"));
    }
    if policy.model.trim().is_empty() {
        return Err(PlannerError::InvalidInput("model is empty"));
    }
    if policy.reasoning_effort.trim().is_empty() {
        return Err(PlannerError::InvalidInput("reasoning effort is empty"));
    }
    Ok(())
}

fn build_plan(
    mission_id: MissionId,
    run_id: RunId,
    model_steps: Vec<ModelStep>,
    policy: &PlannerPolicy,
    usage: PlannerUsage,
    degradation: Option<PlanDegradation>,
) -> Result<PlannerOutcome, PlannerError> {
    if model_steps.is_empty() || model_steps.len() > MAX_STEPS {
        return Err(PlannerError::StepCount);
    }
    let mut node_ids = Vec::with_capacity(model_steps.len());
    let mut nodes = Vec::with_capacity(model_steps.len());
    let mut steps = Vec::with_capacity(model_steps.len());
    for (index, model_step) in model_steps.into_iter().enumerate() {
        if !ROLE_NAMES.contains(&model_step.agent.as_str()) {
            return Err(PlannerError::InvalidRole(model_step.agent));
        }
        let title = truncate_chars(model_step.title.trim(), 80);
        let objective = truncate_chars(model_step.instruction.trim(), 1200);
        if title.is_empty() {
            return Err(PlannerError::EmptyTitle);
        }
        if objective.is_empty() {
            return Err(PlannerError::EmptyInstruction);
        }
        let node_id = NodeId::new();
        let deps = model_step
            .depends_on
            .into_iter()
            .map(|dependency| {
                node_ids
                    .get(dependency)
                    .copied()
                    .ok_or(PlannerError::InvalidDependency { index, dependency })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let effort = default_effort(&model_step.agent).to_owned();
        let mut spec = NodeSpec::new(model_step.agent.clone(), policy.model.clone())
            .with_objective(role_objective(&model_step.agent, &objective))
            .with_reasoning_effort(effort.clone());
        if let Some(root) = &policy.workspace_root {
            spec = spec.with_workspace_root(root.clone());
        }
        nodes.push(PlanNode {
            node_id,
            deps: deps.clone(),
            spec,
            retry_budget: policy.retry_budget,
        });
        steps.push(PlanStep {
            node_id,
            title,
            agent: model_step.agent,
            model: policy.model.clone(),
            objective,
            depends_on: deps,
            retry_budget: policy.retry_budget,
            workspace_root: policy.workspace_root.clone(),
        });
        node_ids.push(node_id);
    }
    let plan = Plan {
        plan_id: run_id.to_string(),
        mission_id,
        run_id,
        nodes,
    };
    validate_plan(&plan)?;
    Ok(PlannerOutcome {
        plan,
        steps,
        usage,
        degradation,
    })
}

fn fallback_plan(
    mission_id: MissionId,
    run_id: RunId,
    input: &PlannerInput,
    policy: &PlannerPolicy,
    usage: PlannerUsage,
    reason: DegradeReason,
    follow_up: bool,
) -> Result<PlannerOutcome, PlannerError> {
    let follow_up = follow_up || !input.conversation.is_empty() || !input.prior.is_empty();
    let fallback = if follow_up { "operator" } else { "linear4" };
    let definitions: Vec<(&str, &str, Vec<usize>)> = if follow_up {
        vec![("处理追加要求", "operator", vec![])]
    } else {
        vec![
            ("调查目标", "scout", vec![]),
            ("形成结果", "builder", vec![0]),
            ("整理交付", "scribe", vec![1]),
            ("质量检查", "critic", vec![2]),
        ]
    };
    let steps = definitions
        .into_iter()
        .map(|(title, agent, depends_on)| ModelStep {
            title: title.to_owned(),
            agent: agent.to_owned(),
            instruction: input.goal.trim().to_owned(),
            depends_on,
        })
        .collect();
    build_plan(
        mission_id,
        run_id,
        steps,
        policy,
        usage,
        Some(PlanDegradation {
            reason,
            fallback: fallback.to_owned(),
        }),
    )
}

fn planner_prompt(input: &PlannerInput) -> String {
    let conversation = input
        .conversation
        .iter()
        .take(6)
        .cloned()
        .collect::<Vec<_>>();
    let prior = input.prior.iter().take(6).cloned().collect::<Vec<_>>();
    serde_json::to_string(&serde_json::json!({
        "goal": input.goal,
        "conversation": conversation,
        "prior": prior,
    }))
    .expect("planner input serializes")
}

fn role_objective(role: &str, objective: &str) -> String {
    let prompt = ROLE_PROMPTS
        .iter()
        .zip(ROLE_NAMES)
        .find_map(|(prompt, name)| (name == role).then_some(*prompt))
        .unwrap_or("完成分配的目标。");
    format!("角色 {role}。{prompt}\n\n目标：{objective}")
}

fn default_effort(role: &str) -> &'static str {
    if matches!(role, "critic" | "operator") {
        "max"
    } else {
        "high"
    }
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn estimated_tokens(chars: usize) -> u64 {
    chars.div_ceil(4) as u64
}

const PLANNER_SYSTEM_PROMPT: &str = "你是 Hive 的任务规划器。只输出一个 JSON 对象，不要 Markdown。格式：{\"follow_up\":false,\"steps\":[{\"title\":\"不超过80字\",\"agent\":\"scout|builder|scribe|critic|operator\",\"instruction\":\"不超过1200字\",\"depends_on\":[]}]}. steps 必须为1到5项，depends_on 只引用已经出现的步骤下标，禁止自环。角色只能使用白名单。";

#[cfg(test)]
mod tests {
    use super::*;
    use hive_llm::{MockResponse, MockTransport, RetryPolicy};
    use serde_json::json;

    fn policy() -> PlannerPolicy {
        PlannerPolicy {
            model: "mock-model".to_owned(),
            reasoning_effort: "max".to_owned(),
            workspace_root: None,
            retry_budget: 3,
        }
    }

    fn input() -> PlannerInput {
        PlannerInput {
            goal: "ship a feature".to_owned(),
            conversation: Vec::new(),
            prior: Vec::new(),
        }
    }

    fn gateway(script: Vec<MockResponse>) -> Gateway<MockTransport> {
        let catalog = hive_llm::ModelCatalog::from_json_str(
            r#"{"data":[{"id":"mock-model","reasoning_levels":["high","max"]}]}"#,
        )
        .expect("catalog");
        Gateway::with_policy(MockTransport::new(script), RetryPolicy::immediate(0))
            .with_model_catalog(catalog)
    }

    fn completion(body: &str) -> MockResponse {
        MockResponse::json(
            200,
            &json!({
                "id": "planner-1",
                "object": "chat.completion",
                "model": "mock-model",
                "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": body}}],
                "usage": {"prompt_tokens": 4, "completion_tokens": 6, "total_tokens": 10}
            }),
        )
    }

    #[test]
    fn maps_index_dependencies_and_validates_roles() {
        let gateway = gateway(vec![completion(
            r#"{"steps":[{"title":"research","agent":"scout","instruction":"look","depends_on":[]},{"title":"build","agent":"builder","instruction":"make","depends_on":[0]}]}"#,
        )]);
        let outcome = plan_goal(
            &gateway,
            MissionId::new(),
            RunId::new(),
            &input(),
            &policy(),
        )
        .expect("plan");
        assert_eq!(outcome.plan.nodes.len(), 2);
        assert_eq!(
            outcome.plan.nodes[1].deps,
            vec![outcome.plan.nodes[0].node_id]
        );
        assert_eq!(outcome.usage.total_tokens, 10);
        assert!(outcome.degradation.is_none());
    }

    #[test]
    fn bad_json_and_empty_steps_degrade_to_linear4() {
        for body in ["not json", r#"{"steps":[]}"#] {
            let gateway = gateway(vec![completion(body)]);
            let outcome = plan_goal(
                &gateway,
                MissionId::new(),
                RunId::new(),
                &input(),
                &policy(),
            )
            .expect("fallback");
            assert_eq!(outcome.plan.nodes.len(), 4);
            assert_eq!(outcome.degradation.unwrap().fallback, "linear4".to_owned());
        }
    }

    #[test]
    fn model_error_and_follow_up_use_operator_fallback() {
        let gateway = gateway(vec![MockResponse::text(429, "rate limited")]);
        let mut follow_up = input();
        follow_up.conversation.push("previous request".to_owned());
        let outcome = plan_goal(
            &gateway,
            MissionId::new(),
            RunId::new(),
            &follow_up,
            &policy(),
        )
        .expect("fallback");
        assert_eq!(outcome.plan.nodes.len(), 1);
        assert_eq!(outcome.steps[0].agent, "operator");
        assert_eq!(outcome.usage.requests, 1);
        assert!(outcome.usage.total_tokens > 0);
    }

    #[test]
    fn invalid_role_forward_dependency_and_cycle_are_rejected() {
        for body in [
            r#"{"steps":[{"title":"x","agent":"admin","instruction":"x","depends_on":[]}]}"#,
            r#"{"steps":[{"title":"x","agent":"scout","instruction":"x","depends_on":[1]},{"title":"y","agent":"builder","instruction":"y","depends_on":[]}]}"#,
            r#"{"steps":[{"title":"x","agent":"scout","instruction":"x","depends_on":[0]}]}"#,
        ] {
            let gateway = gateway(vec![completion(body)]);
            let outcome = plan_goal(
                &gateway,
                MissionId::new(),
                RunId::new(),
                &input(),
                &policy(),
            )
            .expect("degraded fallback");
            assert_eq!(
                outcome.degradation.unwrap().reason,
                DegradeReason::InvalidPlan
            );
        }
    }

    #[test]
    fn six_steps_degrade_and_five_steps_are_accepted() {
        let six = (0..6)
            .map(|index| {
                json!({
                    "title": format!("step {index}"),
                    "agent": "scout",
                    "instruction": "inspect",
                    "depends_on": [],
                })
            })
            .collect::<Vec<_>>();
        let six_gateway = gateway(vec![completion(&json!({"steps": six}).to_string())]);
        let outcome = plan_goal(
            &six_gateway,
            MissionId::new(),
            RunId::new(),
            &input(),
            &policy(),
        )
        .expect("fallback");
        assert_eq!(
            outcome.degradation.unwrap().reason,
            DegradeReason::InvalidPlan
        );

        let five = (0..5)
            .map(|index| {
                json!({
                    "title": format!("step {index}"),
                    "agent": "scout",
                    "instruction": "inspect",
                    "depends_on": [],
                })
            })
            .collect::<Vec<_>>();
        let five_gateway = gateway(vec![completion(&json!({"steps": five}).to_string())]);
        let outcome = plan_goal(
            &five_gateway,
            MissionId::new(),
            RunId::new(),
            &input(),
            &policy(),
        )
        .expect("five steps");
        assert_eq!(outcome.plan.nodes.len(), 5);
        assert!(outcome.degradation.is_none());
    }

    #[test]
    fn reconstruction_requires_steps_and_rebuilds_specs() {
        let mission_id = MissionId::new();
        let run_id = RunId::new();
        let gateway = gateway(vec![completion(
            r#"{"steps":[{"title":"research","agent":"scout","instruction":"look","depends_on":[]}]}"#,
        )]);
        let outcome = plan_goal(&gateway, mission_id, run_id, &input(), &policy()).expect("plan");
        let payload = serde_json::to_value(serde_json::json!({
            "plan_id": outcome.plan.plan_id,
            "nodes": [{"node_id": outcome.plan.nodes[0].node_id.to_string(), "deps": []}],
            "steps": outcome.steps,
            "usage": outcome.usage,
        }))
        .expect("payload");
        let rebuilt = plan_from_payload(mission_id, run_id, &payload).expect("rebuild");
        assert_eq!(rebuilt, outcome.plan);
        assert_eq!(
            plan_from_payload(mission_id, run_id, &json!({"plan_id":"old","nodes":[]}))
                .unwrap_err(),
            ReconstructionError::MissingSteps
        );
    }
}
