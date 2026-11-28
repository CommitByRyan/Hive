import type {
  ApprovalDetail,
  DiffPayload,
  StoreError,
  Worktree,
  WorktreeDiff,
  WorktreeStatus,
} from "../../data";

const SENSITIVE_KEY_PATTERN =
  /((?:api[_-]?key|token|authorization|cookie|secret|password)\s*[:=]\s*)(["']?)[^"',}\s]+/gi;
const BEARER_PATTERN = /(Bearer\s+)[A-Za-z0-9._~+/=-]+/gi;

export function redactReviewText(value: string): string {
  return value
    .replace(SENSITIVE_KEY_PATTERN, (_match, prefix: string, quote: string) => `${prefix}${quote}[redacted]`)
    .replace(BEARER_PATTERN, "$1[redacted]");
}

export function formatArgumentsPreview(approval: ApprovalDetail): string {
  if (!approval.arguments_preview.trim()) {
    return "参数预览未提供";
  }
  return redactReviewText(approval.arguments_preview);
}

export function formatTimestamp(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  return date.toLocaleString();
}

export function worktreeLabel(worktree: Worktree): string {
  return worktree.branch || worktree.id;
}

export function worktreeRisk(worktree: Worktree, status: WorktreeStatus | null): "clean" | "dirty" | "risk" {
  if (worktree.dirty) return "dirty";
  if ((status?.staged.length ?? 0) + (status?.unstaged.length ?? 0) + (status?.untracked.length ?? 0) > 0) return "risk";
  return "clean";
}

export function worktreeStatusLabel(worktree: Worktree, status: WorktreeStatus | null): string {
  if (status) {
    return `${status.branch} · ahead ${status.ahead} / behind ${status.behind} · staged ${status.staged.length} / unstaged ${status.unstaged.length} / untracked ${status.untracked.length}`;
  }
  return `${worktree.branch} · ${worktree.base_revision.slice(0, 8)}`;
}

export function statusFileList(status: WorktreeStatus | null): string[] {
  return [...(status?.staged ?? []), ...(status?.unstaged ?? []), ...(status?.untracked ?? [])].sort();
}

export function diffFiles(diff: DiffPayload | null): string[] {
  if (!diff) return [];
  const files = new Set<string>();
  const filePattern = /^diff --git a\/(.+) b\/(.+)$/gm;
  let match = filePattern.exec(diff.patch);
  while (match) {
    files.add(match[1] === match[2] ? match[1] : `${match[1]} → ${match[2]}`);
    match = filePattern.exec(diff.patch);
  }
  return [...files].sort();
}

export function diffHeader(diff: DiffPayload | null): string {
  if (!diff) return "无 diff 或由服务端未提供";
  return `${diff.path || "整树"} @ ${diff.base.slice(0, 8)} · +${diff.stats.additions} / -${diff.stats.deletions}`;
}

export function worktreePathLabel(worktree: Worktree): string {
  return worktree.path || "路径未提供";
}

export function worktreeOwnerLabel(worktree: Worktree): string {
  if (worktree.id.startsWith("n_")) return worktree.id;
  return "非 node worktree";
}

export function isReviewWorktreeDirty(worktree: Worktree, status: WorktreeStatus | null): boolean {
  return worktree.dirty || statusFileList(status).length > 0;
}

export function mergePreview(approval: ApprovalDetail | null): {
  targetRef: string;
  baseRevision: string;
  conflictPaths: string[];
} | null {
  if (!approval || approval.state !== "pending" || approval.tool_name !== "git.merge") return null;
  const conflictPaths = approval.diff ? diffFiles(approval.diff).filter((path) => path.includes("CONFLICT")) : [];
  return {
    targetRef: "branch",
    baseRevision: approval.diff?.base ?? worktreeBaseFromArguments(approval),
    conflictPaths,
  };
}

function worktreeBaseFromArguments(approval: ApprovalDetail): string {
  const value = approval.arguments;
  if (value && typeof value === "object" && "base_revision" in value) {
    const base = (value as Record<string, unknown>).base_revision;
    if (typeof base === "string") return base;
  }
  return "未知";
}

export function reviewErrorMessage(error: StoreError | null, fallback: string): string {
  return error ? `${error.status ? `HTTP ${error.status} ` : ""}${error.code}: ${error.message}` : fallback;
}
