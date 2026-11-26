import type {
  ApprovalDecisionResponse,
  ApprovalDetail,
  CreateMissionRequest,
  CreateMissionResponse,
  HealthLiveResponse,
  HealthReadyResponse,
  HealthResponse,
  MergeDecision,
  MergeRequestResponse,
  MissionDetailResponse,
  MissionsResponse,
  ModelsResponse,
  PostMessageResponse,
  SseFrame,
  StateResponse,
  TranscriptResponse,
  WorktreeDiff,
  WorktreeStatus,
  WorktreesResponse,
  ControlMissionResponse,
  ControlNodeResponse,
} from "./types";
import {
  ApiAbortError,
  ApiError,
  ApiNetworkError,
  ApiTimeoutError,
  isAbortError,
  parseErrorPayload,
} from "./errors";
import { connectSseStream, type FetchLike, type SseHandle } from "./sse";

export {
  ApiAbortError,
  ApiError,
  ApiNetworkError,
  ApiTimeoutError,
  parseErrorPayload,
} from "./errors";
export type { FetchLike, SseHandle } from "./sse";

const DEFAULT_TIMEOUT_MS = 15_000;

export interface ApiClientOptions {
  baseUrl: string;
  /** Injected by the caller (Tauri sidecar handshake). Never persisted here. */
  token?: string;
  fetchImpl?: FetchLike;
  timeoutMs?: number;
}

export interface QueryValue {
  [key: string]: string | number | boolean | null | undefined;
}

export interface MissionQuery extends QueryValue {
  events_after_seq?: number;
  events_limit?: number;
  runs_limit?: number;
  nodes_limit?: number;
}

export interface TranscriptQuery extends QueryValue {
  turn_limit?: number;
  turn_offset?: number;
}

export interface EventStreamOptions {
  missionId?: string;
  afterSeq?: number;
  lastEventId?: string | number;
  signal?: AbortSignal;
  onFrame: (frame: SseFrame) => void;
  onOpen?: (status: number) => void;
}

export interface DeltaStreamOptions {
  missionId: string;
  signal?: AbortSignal;
  onFrame: (frame: SseFrame) => void;
  onOpen?: (status: number) => void;
}

export interface EventStreamHandle extends SseHandle {}

function trimBaseUrl(baseUrl: string): string {
  return baseUrl.replace(/\/+$/, "");
}

function withQuery(path: string, query?: QueryValue): string {
  if (!query) {
    return path;
  }
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null || value === "") {
      continue;
    }
    params.set(key, String(value));
  }
  const encoded = params.toString();
  return encoded ? `${path}?${encoded}` : path;
}

export class HiveApiClient {
  readonly baseUrl: string;
  #token: string | undefined;
  #fetch: FetchLike;
  #timeoutMs: number;

  constructor(options: ApiClientOptions) {
    this.baseUrl = trimBaseUrl(options.baseUrl);
    this.#token = options.token?.trim() || undefined;
    this.#fetch = options.fetchImpl ?? ((input, init) => fetch(input, init));
    this.#timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  }

  /** Safe for logging/serialization: the bearer token is private. */
  toJSON(): { baseUrl: string } {
    return { baseUrl: this.baseUrl };
  }

  #url(path: string): string {
    return `${this.baseUrl}${path}`;
  }

  #headers(jsonBody: boolean): Record<string, string> {
    const headers: Record<string, string> = { Accept: "application/json" };
    if (jsonBody) {
      headers["Content-Type"] = "application/json";
    }
    if (this.#token) {
      headers.Authorization = `Bearer ${this.#token}`;
    }
    return headers;
  }

  async #request<T>(
    method: string,
    path: string,
    body?: unknown,
    signal?: AbortSignal,
  ): Promise<T> {
    if (signal?.aborted) {
      throw new ApiAbortError();
    }
    const controller = new AbortController();
    let timedOut = false;
    const abortExternal = () => controller.abort();
    signal?.addEventListener("abort", abortExternal, { once: true });
    const timer = setTimeout(() => {
      timedOut = true;
      controller.abort();
    }, this.#timeoutMs);

    try {
      const response = await this.#fetch(this.#url(path), {
        method,
        headers: this.#headers(body !== undefined),
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: controller.signal,
        cache: "no-store",
      });
      const text = await response.text();
      if (!response.ok) {
        throw parseErrorPayload(response.status, text);
      }
      if (!text) {
        return undefined as T;
      }
      try {
        return JSON.parse(text) as T;
      } catch {
        throw new ApiError(
          response.status,
          "invalid_response",
          "server returned non-JSON body",
        );
      }
    } catch (error) {
      if (error instanceof ApiError) {
        throw error;
      }
      if (timedOut) {
        throw new ApiTimeoutError(this.#timeoutMs);
      }
      if (signal?.aborted || isAbortError(error)) {
        throw new ApiAbortError();
      }
      throw new ApiNetworkError(
        error instanceof Error ? error.message : String(error),
      );
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener("abort", abortExternal);
    }
  }

  #get<T>(path: string, query?: QueryValue, signal?: AbortSignal): Promise<T> {
    return this.#request<T>("GET", withQuery(path, query), undefined, signal);
  }

  #post<T>(path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
    return this.#request<T>("POST", path, body, signal);
  }

  async #openStream(
    path: string,
    options: { signal?: AbortSignal; lastEventId?: string | number; onOpen?: (status: number) => void; onFrame: (frame: SseFrame) => void },
  ): Promise<SseHandle> {
    const headers: Record<string, string> = {};
    if (this.#token) {
      headers.Authorization = `Bearer ${this.#token}`;
    }
    if (options.lastEventId !== undefined && options.lastEventId !== null && options.lastEventId !== "") {
      headers["Last-Event-ID"] = String(options.lastEventId);
    }
    return connectSseStream({
      url: this.#url(path),
      headers,
      fetchImpl: this.#fetch,
      signal: options.signal,
      onOpen: options.onOpen,
      onFrame: options.onFrame,
    });
  }

  health(signal?: AbortSignal): Promise<HealthResponse> {
    return this.#get<HealthResponse>("/api/health", undefined, signal);
  }

  healthLive(signal?: AbortSignal): Promise<HealthLiveResponse> {
    return this.#get<HealthLiveResponse>("/api/health/live", undefined, signal);
  }

  healthReady(signal?: AbortSignal): Promise<HealthReadyResponse> {
    return this.#get<HealthReadyResponse>("/api/health/ready", undefined, signal);
  }

  state(signal?: AbortSignal): Promise<StateResponse> {
    return this.#get<StateResponse>("/api/state", undefined, signal);
  }

  models(signal?: AbortSignal): Promise<ModelsResponse> {
    return this.#get<ModelsResponse>("/api/models", undefined, signal);
  }

  listMissions(
    options: { limit?: number; offset?: number } = {},
    signal?: AbortSignal,
  ): Promise<MissionsResponse> {
    return this.#get<MissionsResponse>(
      "/api/missions",
      { limit: options.limit, offset: options.offset },
      signal,
    );
  }

  createMission(
    request: CreateMissionRequest,
    signal?: AbortSignal,
  ): Promise<CreateMissionResponse> {
    return this.#post<CreateMissionResponse>("/api/missions", request, signal);
  }

  getMission(
    missionId: string,
    query: MissionQuery = {},
    signal?: AbortSignal,
  ): Promise<MissionDetailResponse> {
    return this.#get<MissionDetailResponse>(
      `/api/missions/${encodeURIComponent(missionId)}`,
      query,
      signal,
    );
  }

  transcript(
    missionId: string,
    query: TranscriptQuery = {},
    signal?: AbortSignal,
  ): Promise<TranscriptResponse> {
    return this.#get<TranscriptResponse>(
      `/api/missions/${encodeURIComponent(missionId)}/transcript`,
      query,
      signal,
    );
  }

  postMessage(
    missionId: string,
    content: string,
    signal?: AbortSignal,
  ): Promise<PostMessageResponse> {
    return this.#post<PostMessageResponse>(
      `/api/missions/${encodeURIComponent(missionId)}/messages`,
      { content },
      signal,
    );
  }

  pauseMission(missionId: string, signal?: AbortSignal): Promise<ControlMissionResponse> {
    return this.#post<ControlMissionResponse>(
      `/api/missions/${encodeURIComponent(missionId)}/pause`,
      {},
      signal,
    );
  }

  resumeMission(missionId: string, signal?: AbortSignal): Promise<ControlMissionResponse> {
    return this.#post<ControlMissionResponse>(
      `/api/missions/${encodeURIComponent(missionId)}/resume`,
      {},
      signal,
    );
  }

  cancelMission(missionId: string, signal?: AbortSignal): Promise<ControlMissionResponse> {
    return this.#post<ControlMissionResponse>(
      `/api/missions/${encodeURIComponent(missionId)}/cancel`,
      {},
      signal,
    );
  }

  retryNode(nodeId: string, signal?: AbortSignal): Promise<ControlNodeResponse> {
    return this.#post<ControlNodeResponse>(
      `/api/nodes/${encodeURIComponent(nodeId)}/retry`,
      {},
      signal,
    );
  }

  abortNode(nodeId: string, signal?: AbortSignal): Promise<ControlNodeResponse> {
    return this.#post<ControlNodeResponse>(
      `/api/nodes/${encodeURIComponent(nodeId)}/abort`,
      {},
      signal,
    );
  }

  getApproval(approvalId: string, signal?: AbortSignal): Promise<ApprovalDetail> {
    return this.#get<ApprovalDetail>(
      `/api/approvals/${encodeURIComponent(approvalId)}`,
      undefined,
      signal,
    );
  }

  decideApproval(
    approvalId: string,
    decision: MergeDecision,
    note?: string,
    signal?: AbortSignal,
  ): Promise<ApprovalDecisionResponse> {
    return this.#post<ApprovalDecisionResponse>(
      `/api/approvals/${encodeURIComponent(approvalId)}`,
      note === undefined ? { decision } : { decision, note },
      signal,
    );
  }

  listWorktrees(signal?: AbortSignal): Promise<WorktreesResponse> {
    return this.#get<WorktreesResponse>("/api/worktrees", undefined, signal);
  }

  worktreeStatus(worktreeId: string, signal?: AbortSignal): Promise<WorktreeStatus> {
    return this.#get<WorktreeStatus>(
      `/api/worktrees/${encodeURIComponent(worktreeId)}/status`,
      undefined,
      signal,
    );
  }

  worktreeDiff(
    worktreeId: string,
    options: { path?: string; base?: string } = {},
    signal?: AbortSignal,
  ): Promise<WorktreeDiff> {
    return this.#get<WorktreeDiff>(
      `/api/worktrees/${encodeURIComponent(worktreeId)}/diff`,
      options,
      signal,
    );
  }

  /**
   * Merge is preview-only: B04 creates a pending approval and writes nothing.
   * Execution happens in `applyMerge` (approval decision approve).
   */
  mergeWorktree(worktreeId: string, signal?: AbortSignal): Promise<MergeRequestResponse> {
    return this.#post<MergeRequestResponse>(
      `/api/worktrees/${encodeURIComponent(worktreeId)}/merge`,
      {},
      signal,
    );
  }

  applyMerge(approvalId: string, note?: string, signal?: AbortSignal): Promise<ApprovalDecisionResponse> {
    return this.decideApproval(approvalId, "approve", note, signal);
  }

  streamEvents(options: EventStreamOptions): Promise<EventStreamHandle> {
    const path = withQuery("/api/events", {
      mission_id: options.missionId,
      after_seq: options.afterSeq,
    });
    return this.#openStream(path, {
      signal: options.signal,
      lastEventId: options.lastEventId,
      onOpen: options.onOpen,
      onFrame: options.onFrame,
    });
  }

  streamMissionDeltas(options: DeltaStreamOptions): Promise<SseHandle> {
    return this.#openStream(
      `/api/missions/${encodeURIComponent(options.missionId)}/stream`,
      {
        signal: options.signal,
        onOpen: options.onOpen,
        onFrame: options.onFrame,
      },
    );
  }
}


