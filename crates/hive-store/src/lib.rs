mod error;
mod migration;
mod records;
mod routine;
mod schema;
mod store;
mod time;

/// Highest usable event cursor: 2^53 - 1, the JavaScript safe-integer bound.
pub const MAX_SEQ: u64 = 9_007_199_254_740_991;

/// Version of the snapshot payload/state layout, used to invalidate caches.
pub const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// Version of the Mission transcript projection returned by `GET /api/missions/{id}/transcript`.
pub const TRANSCRIPT_SCHEMA_VERSION: u32 = 1;

pub use error::{StoreError, StoreResult};
pub use migration::{
    backup_database, dry_run_migration, read_schema_version, MigrationDryRunReport,
};
pub use records::{
    can_retry, classify_recovery, AgentMessageKind, AgentMessageRecord, AgentMessageRole,
    AgentSessionRecord, AgentSessionState, ApprovalDecision, ApprovalInput, ApprovalRecord,
    ArtifactRecord, BudgetDimension, BudgetLimits, BudgetRecord, BudgetSummary, HandoffRecord,
    LeaseGuard, MissionAggregate, MissionDegradationInput, MissionListRecord, MissionPlanInput,
    MissionPlanNode, MissionRecord, MissionSnapshotRecord, MissionUsageInput, NewAgentMessage,
    NewAgentSession, NewTurnUsage, NodeRecord, RecoveryDecision, RoutineFireRecord,
    RoutineFireState, RoutineRecord, RunRecord, RunSettlement, SideEffectState, SnapshotInput,
    SnapshotRecord, StateSnapshotRecord, ToolAuditRecord, TranscriptMessage, TranscriptPage,
    TranscriptTurn, TurnRecord, TurnState, TurnUsageRecord, UsageSource, UserTranscriptMessage,
};
pub use routine::{Schedule, DEFAULT_TIMEZONE};
pub use schema::SCHEMA_VERSION;
pub use store::{ArchiveReport, RoutineFireOutcome, Store};
pub use time::{now_ms, now_rfc3339, rfc3339_from_ms};
