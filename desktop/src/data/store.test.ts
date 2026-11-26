import { describe, expect, it } from "vitest";
import { InMemoryStore } from "./store";
import type { AgentDelta, EventEnvelope, MissionDetailResponse } from "./types";

function envelope(seq: number, kind: string, overrides: Partial<EventEnvelope> = {}): EventEnvelope {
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
    ...overrides,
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
    nodes: [
      {
        id: "n_1",
        mission_id: "m_1",
        run_id: "r_1",
        state: "ready",
        attempt_no: 1,
        retry_budget: 3,
        lease_owner: null,
        created_at: "2026-11-26T00:00:00Z",
        updated_at: "2026-11-26T00:00:00Z",
        deps: [],
      },
    ],
    events,
    artifacts: [],
    messages: [],
    approvals: [],
    last_seq: lastSeq,
  };
}

function delta(overrides: Partial<AgentDelta> = {}): AgentDelta {
  return {
    mission_id: "m_1",
    node_id: "n_1",
    session_id: "a_1",
    turn_id: "tn_1",
    attempt_no: 1,
    index: 0,
    kind: "text",
    delta: "hello",
    model: "auto/deepseek-v4-pro",
    created_at_ms: 10,
    ...overrides,
  };
}

describe("InMemoryStore events", () => {
  it("deduplicates by event_id and seq", () => {
    const store = new InMemoryStore();
    store.setActiveMission("m_1");
    store.applyMissionDetail(detail(0));

    expect(store.applyEvent(envelope(1, "mission.created"))).toBe(true);
    expect(store.applyEvent(envelope(1, "mission.created"))).toBe(false);
    expect(store.applyEvent(envelope(1, "mission.created", { event_id: "e_other" }))).toBe(false);

    const snapshot = store.getSnapshot();
    expect(snapshot.events).toHaveLength(1);
    expect(snapshot.lastSeq).toBe(1);
  });

  it("keeps mission and node state consistent with mission/node events", () => {
    const store = new InMemoryStore();
    store.setActiveMission("m_1");
    store.applyMissionDetail(detail(0));

    store.applyEvent(envelope(1, "mission.created"));
    store.applyEvent(envelope(2, "mission.started"));
    store.applyEvent(envelope(3, "node.started", { node_id: "n_1" }));

    const snapshot = store.getSnapshot();
    expect(snapshot.mission?.state).toBe("running");
    expect(snapshot.nodes[0].state).toBe("running");
    expect(snapshot.mission?.last_seq).toBe(3);
  });

  it("does not regress lastSeq when a stale detail snapshot arrives", () => {
    const store = new InMemoryStore();
    store.setActiveMission("m_1");
    store.applyMissionDetail(detail(5));
    store.applyEvent(envelope(6, "mission.paused"));
    store.applyMissionDetail(detail(4));
    expect(store.getSnapshot().lastSeq).toBe(6);
  });
});

describe("InMemoryStore deltas", () => {
  it("appends text deltas and drops exact duplicates", () => {
    const store = new InMemoryStore();
    store.setActiveMission("m_1");

    expect(store.applyDelta(delta())).toBe(true);
    expect(store.applyDelta(delta())).toBe(false);
    expect(store.applyDelta(delta({ index: 1, delta: " world" }))).toBe(true);

    const snapshot = store.getSnapshot();
    expect(snapshot.deltaFrames.tn_1).toHaveLength(2);
    expect(snapshot.deltaText.tn_1).toBe("hello world");
  });

  it("clears ephemeral buffers when the authoritative transcript is re-pulled", () => {
    const store = new InMemoryStore();
    store.setActiveMission("m_1");
    store.applyDelta(delta());

    store.setTranscript({
      mission_id: "m_1",
      schema_version: 1,
      last_seq: 3,
      has_more: false,
      turns: [],
      user_messages: [],
    });

    const snapshot = store.getSnapshot();
    expect(snapshot.deltaFrames).toEqual({});
    expect(snapshot.deltaText).toEqual({});
    expect(snapshot.lastSeq).toBe(3);
  });
});
