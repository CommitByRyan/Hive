import { describe, expect, it } from "vitest";
import { ApiError, HiveApiClient } from "./http";
import {
  SseParser,
  connectSseStream,
  type SseHandle,
} from "./sse";
import type { AgentDelta, EventEnvelope, SseFrame } from "./types";

function streamResponse(chunks: string[]): Response {
  const encoder = new TextEncoder();
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(encoder.encode(chunk));
      }
      controller.close();
    },
  });
  return new Response(body, {
    status: 200,
    headers: { "Content-Type": "text/event-stream" },
  });
}

function eventEnvelope(seq: number, kind: string): EventEnvelope {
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

describe("SseParser", () => {
  it("parses frames split across chunks, CRLF and multi-line data", () => {
    const frames: SseFrame[] = [];
    const parser = new SseParser((frame) => frames.push(frame));
    parser.push("retry: 2500\r\n\r\n");
    parser.push('id: 7\r\nevent: mission.created\r\ndata: {"seq":');
    parser.push('7}\r\n\r\nevent: node.tool_result\ndata: line-1\ndata: line-2\n\n');
    parser.end();

    expect(frames).toHaveLength(2);
    expect(frames[0]).toMatchObject({
      id: "7",
      event: "mission.created",
      data: '{"seq":7}',
    });
    expect(frames[1]).toMatchObject({
      event: "node.tool_result",
      data: "line-1\nline-2",
    });
  });

  it("ignores comments/heartbeats and flushes a trailing frame", () => {
    const frames: SseFrame[] = [];
    const parser = new SseParser((frame) => frames.push(frame));
    parser.push(": heartbeat\n\n");
    parser.push("event: agent.delta\ndata: {\"kind\":\"text\"}");
    parser.end();
    expect(frames).toEqual([
      { id: undefined, event: "agent.delta", data: '{"kind":"text"}', retry: undefined },
    ]);
  });
});

describe("connectSseStream", () => {
  it("streams frames over fetch with an Authorization header", async () => {
    const frames: SseFrame[] = [];
    let seenUrl = "";
    let seenHeaders: Record<string, string> = {};
    const fetchImpl = async (input: string | URL | Request, init?: RequestInit) => {
      seenUrl = String(input);
      seenHeaders = init?.headers as Record<string, string>;
      return streamResponse([
        'id: 1\nevent: mission.created\ndata: {"seq":1}\n\n',
      ]);
    };

    const handle = await connectSseStream({
      url: "http://127.0.0.1:1/api/events?after_seq=0",
      headers: { Authorization: "Bearer token-1" },
      fetchImpl,
      onFrame: (frame) => frames.push(frame),
    });
    await handle.done;

    expect(handle.status).toBe(200);
    expect(frames).toHaveLength(1);
    expect(frames[0].event).toBe("mission.created");
    expect(seenUrl).not.toContain("token-1");
    expect(seenHeaders.Authorization).toBe("Bearer token-1");
    expect(seenHeaders.Accept).toBe("text/event-stream");
  });

  it("surfaces SSE HTTP errors as ApiError envelopes", async () => {
    const fetchImpl = async () =>
      new Response(
        JSON.stringify({ error: { code: "unauthorized", message: "bad token" } }),
        { status: 401 },
      );
    await expect(
      connectSseStream({
        url: "http://127.0.0.1:1/api/events",
        fetchImpl,
        onFrame: () => {},
      }),
    ).rejects.toMatchObject({ code: "unauthorized", status: 401 });
  });

  it("builds event-stream URLs without putting the token in the query", async () => {
    let seen = "";
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      token: "secret",
      fetchImpl: async (input) => {
        seen = String(input);
        return streamResponse([]);
      },
    });
    const handle = await client.streamEvents({ missionId: "m_1", afterSeq: 3, onFrame: () => {} });
    await handle.done;
    expect(seen).toContain("mission_id=m_1");
    expect(seen).toContain("after_seq=3");
    expect(seen).not.toContain("secret");
  });
});

describe("delta parsing", () => {
  it("keeps the documented delta fields", () => {
    const delta: AgentDelta = {
      mission_id: "m_1",
      node_id: "n_1",
      session_id: "a_1",
      turn_id: "tn_1",
      attempt_no: 1,
      index: 0,
      kind: "text",
      delta: "hello",
      model: "auto/deepseek-v4-pro",
      created_at_ms: 1,
      tool_call_id: "tc_1",
      tool_name: "fs.write",
    };
    expect(JSON.parse(JSON.stringify(delta))).toMatchObject({
      turn_id: "tn_1",
      kind: "text",
      delta: "hello",
    });
  });
});

describe("event stream handle", () => {
  it("closes an open stream through the handle", async () => {
    let closed = false;
    const client = new HiveApiClient({
      baseUrl: "http://127.0.0.1:1",
      fetchImpl: async (_input, init) =>
        new Response(
          new ReadableStream<Uint8Array>({
            start(controller) {
              init?.signal?.addEventListener("abort", () => {
                closed = true;
                const error = new Error("aborted");
                error.name = "AbortError";
                controller.error(error);
              });
            },
          }),
          { status: 200, headers: { "Content-Type": "text/event-stream" } },
        ),
    });
    const handle = await client.streamEvents({ onFrame: () => {} });
    handle.close();
    await handle.done;
    expect(closed).toBe(true);
  });
});

describe("ApiError contract", () => {
  it("has a stable shape", () => {
    const error = new ApiError(409, "conflict", "bad state");
    expect(error.name).toBe("ApiError");
    expect(error.status).toBe(409);
    expect(error.code).toBe("conflict");
    expect(error.details).toEqual({});
  });
});
