import { describe, expect, it, vi } from "vitest";
import {
  ApiAbortError,
  ApiError,
  ApiTimeoutError,
  HiveApiClient,
  type FetchLike,
} from "./http";
import { InMemoryStore } from "./store";
import type { StateResponse, TranscriptResponse } from "./types";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

const stateBody: StateResponse = {
  schema_version: 7,
  event_schema_version: 1,
  last_seq: 4,
  config: {
    mode: "demo",
    host: "127.0.0.1",
    port: 8765,
    authentication_required: true,
    model_catalog_ready: true,
    approver_identity: "unauthenticated_local_console",
  },
  missions: [],
  approvals: [],
  stats: { missions: 0, runs: 0, nodes: 0, events: 4, pending_approvals: 0 },
};

describe("HiveApiClient", () => {
  it("injects the bearer token and parses the state envelope", async () => {
    const calls: Array<{ url: string; init: RequestInit }> = [];
    const fetchImpl: FetchLike = async (input, init) => {
      calls.push({ url: String(input), init: init ?? {} });
      return jsonResponse(stateBody);
    };
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:9999",
      token: "s3cret-token",
      fetchImpl,
    });

    const state = await client.state();

    expect(state.last_seq).toBe(4);
    expect(state.config.port).toBe(8765);
    expect(calls).toHaveLength(1);
    expect(calls[0].url).toBe("http://127.0.0.1:9999/api/state");
    const headers = calls[0].init.headers as Record<string, string>;
    expect(headers.Authorization).toBe("Bearer s3cret-token");
    expect(headers.Accept).toBe("application/json");
  });

  it("paginates transcript with turn_limit/turn_offset and keeps has_more", async () => {
    let url = "";
    const body: TranscriptResponse = {
      mission_id: "m_1",
      schema_version: 1,
      last_seq: 9,
      has_more: true,
      next_turn_offset: 51,
      turns: [],
      user_messages: [],
    };
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl: async (input) => {
        url = String(input);
        return jsonResponse(body);
      },
    });

    const page = await client.transcript("m_1", { turn_limit: 50, turn_offset: 1 });

    expect(url).toContain("/api/missions/m_1/transcript");
    expect(url).toContain("turn_limit=50");
    expect(url).toContain("turn_offset=1");
    expect(page.has_more).toBe(true);
    expect(page.next_turn_offset).toBe(51);
    expect(page.turns).toEqual([]);
  });

  it("sends JSON bodies only for writes", async () => {
    const calls: RequestInit[] = [];
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl: async (_input, init) => {
        calls.push(init ?? {});
        return jsonResponse({ mission: {}, last_seq: 1 }, 201);
      },
    });

    await client.createMission({ goal: "do work", title: "T" });
    await client.health();

    const writeHeaders = calls[0].headers as Record<string, string>;
    expect(calls[0].method).toBe("POST");
    expect(writeHeaders["Content-Type"]).toBe("application/json");
    expect(calls[0].body).toBe(JSON.stringify({ goal: "do work", title: "T" }));
    const readHeaders = calls[1].headers as Record<string, string>;
    expect(readHeaders["Content-Type"]).toBeUndefined();
  });

  it("maps error envelopes without leaking request details", async () => {
    const token = "top-secret-token";
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      token,
      fetchImpl: async () =>
        jsonResponse(
          { error: { code: "mission_not_found", message: "mission m_x", details: {} } },
          404,
        ),
    });

    const error = await client
      .transcript("m_x")
      .then(() => null)
      .catch((caught: unknown) => caught);

    expect(error).toBeInstanceOf(ApiError);
    const apiError = error as ApiError;
    expect(apiError.status).toBe(404);
    expect(apiError.code).toBe("mission_not_found");
    expect(apiError.message).toBe("mission m_x");
    expect(apiError.message).not.toContain(token);
  });

  it("rejects non-JSON success bodies as invalid_response", async () => {
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl: async () => new Response("<html>oops</html>", { status: 200 }),
    });

    await expect(client.health()).rejects.toMatchObject({
      code: "invalid_response",
    });
  });

  it("maps worktree diff and merge preview/apply onto the B04 routes", async () => {
    const calls: Array<{ url: string; method: string; body: unknown }> = [];
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl: async (input, init) => {
        calls.push({
          url: String(input),
          method: init?.method ?? "GET",
          body: init?.body ? JSON.parse(String(init.body)) : undefined,
        });
        return jsonResponse({});
      },
    });

    await client.worktreeDiff("wt/1", { path: "src/a b.ts", base: "abc123" });
    await client.mergeWorktree("n_1");
    await client.applyMerge("ap_1", "looks good");

    expect(calls[0].url).toBe(
      "http://127.0.0.1:1/api/worktrees/wt%2F1/diff?path=src%2Fa+b.ts&base=abc123",
    );
    expect(calls[1]).toMatchObject({
      url: "http://127.0.0.1:1/api/worktrees/n_1/merge",
      method: "POST",
    });
    expect(calls[2]).toMatchObject({
      url: "http://127.0.0.1:1/api/approvals/ap_1",
      method: "POST",
      body: { decision: "approve", note: "looks good" },
    });
  });

  it("times out in-flight requests with ApiTimeoutError", async () => {
    const fetchImpl: FetchLike = (_input, init) =>
      new Promise((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => {
          const error = new Error("aborted");
          error.name = "AbortError";
          reject(error);
        });
      });
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl,
      timeoutMs: 10,
    });

    await expect(client.health()).rejects.toBeInstanceOf(ApiTimeoutError);
  });

  it("propagates external AbortController cancellation", async () => {
    let started: () => void = () => {};
    const startSignal = new Promise<void>((resolve) => {
      started = resolve;
    });
    const fetchImpl: FetchLike = (_input, init) =>
      new Promise((_resolve, reject) => {
        started();
        init?.signal?.addEventListener("abort", () => {
          const error = new Error("aborted");
          error.name = "AbortError";
          reject(error);
        });
      });
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl,
      timeoutMs: 5_000,
    });
    const controller = new AbortController();
    const pending = client.state(controller.signal);
    await startSignal;
    controller.abort();

    await expect(pending).rejects.toBeInstanceOf(ApiAbortError);

    const preAborted = new AbortController();
    preAborted.abort();
    await expect(client.state(preAborted.signal)).rejects.toBeInstanceOf(ApiAbortError);
  });

  it("never persists the token in storage, serialization or the store", async () => {
    const token = "never-persist-me";
    const setItem = vi.fn();
    const getItem = vi.fn();
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: { setItem, getItem },
    });
    Object.defineProperty(globalThis, "sessionStorage", {
      configurable: true,
      value: { setItem, getItem },
    });
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      token,
      fetchImpl: async () => jsonResponse(stateBody),
    });
    const store = new InMemoryStore();

    const state = await client.state();
    store.applyState(state);

    expect(JSON.stringify(client)).not.toContain(token);
    expect(JSON.stringify(store.getSnapshot())).not.toContain(token);
    expect(setItem).not.toHaveBeenCalled();
    expect(getItem).not.toHaveBeenCalled();
  });
});
