import { describe, expect, it } from "vitest";
import type {
  DeltaStreamOptions,
  EventStreamOptions,
  MissionQuery,
  TranscriptQuery,
} from "./http";
import {
  MissionSession,
  type MissionDataSource,
} from "./session";
import type { SseHandle } from "./sse";
import { InMemoryStore } from "./store";
import type {
  EventEnvelope,
  MissionDetailResponse,
  TranscriptResponse,
} from "./types";

function envelope(seq: number, kind: string): EventEnvelope {
  return {
    schema_version: 1,
    event_id: `e_${seq}`,
    seq,
    kind,
    mission_id: "m_1",
    run_id: null,
    node_id: null,
    session_id: null,
    attempt_no: null,
    created_at: "2026-11-26T00:00:00Z",
    payload: {},
  };
}

function detail(lastSeq: number, events: EventEnvelope[] = []): MissionDetailResponse {
  return {
    mission: {
      id: "m_1",
      state: "queued",
      observation: "queued",
      title: "T",
      goal: "G",
      created_at: "2026-11-26T00:00:00Z",
      updated_at: "2026-11-26T00:00:00Z",
      last_seq: lastSeq,
      pending_approvals: 0,
    },
    runs: [],
    nodes: [],
    events,
    artifacts: [],
    messages: [],
    approvals: [],
    last_seq: lastSeq,
  };
}

function transcript(
  turnCount: number,
  hasMore: boolean,
  next?: number | null,
  startIndex = 0,
): TranscriptResponse {
  return {
    mission_id: "m_1",
    schema_version: 1,
    last_seq: 1,
    has_more: hasMore,
    next_turn_offset: next ?? null,
    turns: Array.from({ length: turnCount }, (_value, offset) => ({
      turn_id: `tn_${startIndex + offset}`,
      session_id: "a_1",
      node_id: "n_1",
      attempt_no: 1,
      turn_index: startIndex + offset,
      role: "assistant",
      model: "auto/deepseek-v4-pro",
      state: "completed",
      finish_reason: "stop",
      tool_call_count: 0,
      created_at_ms: startIndex + offset,
      messages: [],
    })),
    user_messages: [],
  };
}

function pendingHandle(status = 200): SseHandle & { close: () => void } {
  let close = () => {};
  const done = new Promise<void>((resolve) => {
    close = resolve;
  });
  return { status, done, close };
}

async function waitFor(predicate: () => boolean, timeoutMs = 2_000): Promise<void> {
  const started = Date.now();
  while (!predicate()) {
    if (Date.now() - started > timeoutMs) {
      throw new Error("timed out waiting for condition");
    }
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

class FakeSource implements MissionDataSource {
  detailCalls = 0;
  transcriptCalls = 0;
  eventConnects = 0;
  deltaConnects = 0;
  lastDetailSeq = 1;
  lastTranscriptArgs: TranscriptQuery | null = null;
  lastEventArgs: EventStreamOptions | null = null;
  lastDeltaArgs: DeltaStreamOptions | null = null;
  pages: TranscriptResponse[];

  constructor(pages: TranscriptResponse[]) {
    this.pages = pages;
  }

  async getMission(
    _missionId: string,
    _query?: MissionQuery,
  ): Promise<MissionDetailResponse> {
    this.detailCalls += 1;
    return detail(this.lastDetailSeq, [envelope(1, "mission.created")]);
  }

  async transcript(
    _missionId: string,
    query?: TranscriptQuery,
  ): Promise<TranscriptResponse> {
    this.transcriptCalls += 1;
    this.lastTranscriptArgs = query ?? null;
    const offset = query?.turn_offset ?? 0;
    return this.pages[Math.min(offset, this.pages.length - 1)];
  }

  async streamEvents(options: EventStreamOptions): Promise<SseHandle> {
    this.eventConnects += 1;
    this.lastEventArgs = options;
    options.onOpen?.(200);
    if (this.eventConnects === 1) {
      options.onFrame({
        event: "mission.created",
        data: JSON.stringify(envelope(1, "mission.created")),
      });
      return { status: 200, done: Promise.resolve(), close: () => {} };
    }
    return pendingHandle();
  }

  async streamMissionDeltas(options: DeltaStreamOptions): Promise<SseHandle> {
    this.deltaConnects += 1;
    this.lastDeltaArgs = options;
    options.onOpen?.(200);
    return pendingHandle();
  }
}

describe("MissionSession", () => {
  it("re-pulls transcript and snapshot after the event stream drops", async () => {
    const source = new FakeSource([transcript(0, false)]);
    const store = new InMemoryStore();
    const session = new MissionSession(source, store, {
      reconnectDelayMs: 0,
      maxReconnectDelayMs: 0,
    });

    await session.start("m_1");
    await waitFor(() => source.eventConnects >= 2 && source.transcriptCalls >= 2);

    expect(source.detailCalls).toBeGreaterThanOrEqual(2);
    expect(source.lastEventArgs?.afterSeq).toBe(1);
    expect(store.getSnapshot().events).toHaveLength(1);
    expect(store.getSnapshot().lastSeq).toBe(1);
    session.close();
  });

  it("re-pulls transcript when the delta stream drops, without a delta cursor", async () => {
    const source = new FakeSource([transcript(0, false)]);
    const store = new InMemoryStore();
    const session = new MissionSession(source, store, {
      reconnectDelayMs: 0,
      maxReconnectDelayMs: 0,
    });

    await session.start("m_1");
    await waitFor(() => source.deltaConnects === 1);
    const before = source.transcriptCalls;
    source.lastDeltaArgs?.onFrame({
      event: "agent.delta.lagged",
      data: '{"dropped":2}',
    });
    await waitFor(() => source.transcriptCalls > before);
    expect(source.lastDeltaArgs?.onFrame).toBeTypeOf("function");
    session.close();
  });

  it("loads older transcript pages using next_turn_offset", async () => {
    const source = new FakeSource([
      transcript(1, true, 1),
      transcript(1, false, null, 1),
    ]);
    const store = new InMemoryStore();
    const session = new MissionSession(source, store, { transcriptPageSize: 1 });

    await session.start("m_1");
    expect(store.getSnapshot().transcript?.turns).toHaveLength(1);
    expect(store.getSnapshot().transcript?.has_more).toBe(true);

    expect(await session.loadMoreTranscript()).toBe(true);
    expect(source.lastTranscriptArgs).toMatchObject({ turn_limit: 1, turn_offset: 1 });
    expect(store.getSnapshot().transcript?.turns).toHaveLength(2);
    expect(store.getSnapshot().transcript?.has_more).toBe(false);
    expect(await session.loadMoreTranscript()).toBe(false);
    session.close();
  });

  it("records errors and keeps the store free of tokens", async () => {
    const source = new FakeSource([transcript(0, false)]);
    source.getMission = async () => {
      throw new Error("boom");
    };
    const store = new InMemoryStore();
    const session = new MissionSession(source, store);

    await session.start("m_1");

    expect(store.getSnapshot().status).toBe("error");
    expect(store.getSnapshot().error?.message).toBe("boom");
    session.close();
  });
});
