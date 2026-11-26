import { spawn, type ChildProcessByStdio } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { randomBytes } from "node:crypto";
import type { Readable } from "node:stream";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ApiError, HiveApiClient } from "./http";
import type { SseHandle } from "./sse";
import type { SseFrame } from "./types";

const serverBin =
  process.env.HIVE_SERVER_BIN ??
  fileURLToPath(new URL("../../../target/debug/hive-server.exe", import.meta.url));
const hasServer = existsSync(serverBin);

let child: ChildProcessByStdio<null, Readable, Readable> | null = null;
let tempDir = "";
let baseUrl = "";
let port = 0;
let token = "";
let readyLine = "";
const stderrChunks: string[] = [];

function withTimeout<T>(promise: Promise<T>, ms: number, label: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`${label} timed out after ${ms} ms`)), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}

describe.skipIf(!hasServer)("live Hive server", () => {
  beforeAll(async () => {
    tempDir = mkdtempSync(path.join(tmpdir(), "hive-f03-"));
    token = randomBytes(16).toString("hex");
    const server = spawn(serverBin, [], {
      cwd: tempDir,
      env: {
        ...process.env,
        HIVE_HOST: "127.0.0.1",
        HIVE_PORT: "0",
        HIVE_DATA_DIR: path.join(tempDir, "data"),
        HIVE_SANDBOX_DIR: path.join(tempDir, "sandbox"),
        HIVE_BASE_URL: "http://127.0.0.1:1/v1",
        HIVE_RETENTION_DAYS: "0",
        HIVE_MAX_PARALLEL: "1",
        HIVE_TOKEN: token,
      },
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    child = server;
    server.stderr.on("data", (chunk: Buffer) => {
      stderrChunks.push(chunk.toString("utf8"));
    });

    const ready = new Promise<void>((resolve, reject) => {
      let buffer = "";
      const timer = setTimeout(
        () => reject(new Error("HIVE_READY was not printed within 30s")),
        30_000,
      );
      server.stdout.on("data", (chunk: Buffer) => {
        buffer += chunk.toString("utf8");
        for (;;) {
          const newline = buffer.indexOf("\n");
          if (newline === -1) {
            break;
          }
          const line = buffer.slice(0, newline).trim();
          buffer = buffer.slice(newline + 1);
          const match = /^HIVE_READY host=(\S+) port=(\d+)$/.exec(line);
          if (match) {
            readyLine = line;
            port = Number(match[2]);
            baseUrl = `http://${match[1]}:${match[2]}`;
            clearTimeout(timer);
            resolve();
          }
        }
      });
      server.once("exit", (code) => {
        clearTimeout(timer);
        reject(new Error(`server exited before ready (code ${code ?? "null"})`));
      });
    });
    await ready;
  }, 40_000);

  afterAll(async () => {
    if (child && child.exitCode === null) {
      child.kill();
      await withTimeout(
        new Promise<void>((resolve) => child?.once("exit", () => resolve())),
        5_000,
        "server shutdown",
      ).catch(() => {});
    }
    if (tempDir) {
      const root = path.resolve(tmpdir());
      const target = path.resolve(tempDir);
      if (target.startsWith(root + path.sep)) {
        rmSync(target, { recursive: true, force: true });
      }
    }
  }, 20_000);

  it("prints the HIVE_READY handshake and rejects a missing bearer token", async () => {
    expect(readyLine).toBe(`HIVE_READY host=127.0.0.1 port=${port}`);
    console.info(`[live-server] ${readyLine}`);
    const anonymous = new HiveApiClient({ baseUrl });
    const error = await anonymous
      .state()
      .then(() => null)
      .catch((caught: unknown) => caught);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(401);
    expect((error as ApiError).code).toBe("unauthorized");
    console.info("[live-server] GET /api/state without bearer -> 401 unauthorized");
  });

  it("serves health/state/models and a mission over real HTTP", async () => {
    const client = new HiveApiClient({ baseUrl, token });
    const health = await client.health();
    expect(health.ok).toBe(true);
    expect(health.schema_version).toBe(7);
    expect(health.authentication_required).toBe(true);

    const state = await client.state();
    expect(state.schema_version).toBe(7);
    expect(state.config.port).toBe(port);

    const models = await client.models();
    expect(models.count).toBe(models.models.length);
    console.info(
      `[live-server] /api/health=200 schema=${health.schema_version}; /api/state=200 port=${state.config.port}; /api/models=200 count=${models.count}`,
    );

    const created = await client.createMission({ title: "F03 live", goal: "F03 live integration" });
    expect(created.mission.id).toMatch(/^m_/);

    const transcript = await client.transcript(created.mission.id);
    expect(transcript.mission_id).toBe(created.mission.id);
    expect(transcript.has_more).toBe(false);
  });

  it("completes a real SSE handshake and receives a persisted event", async () => {
    const client = new HiveApiClient({ baseUrl, token });
    const created = await client.createMission({ title: "F03 sse", goal: "F03 sse" });
    const holder: { current: SseHandle | null } = { current: null };
    const frame = new Promise<SseFrame>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("no SSE frame within 10s")), 10_000);
      client
        .streamEvents({
          missionId: created.mission.id,
          afterSeq: 0,
          onFrame: (incoming) => {
            if (incoming.event === "mission.created") {
              clearTimeout(timer);
              resolve(incoming);
            }
          },
        })
        .then((opened) => {
          holder.current = opened;
          opened.done.catch(() => {});
        })
        .catch((error: unknown) => {
          clearTimeout(timer);
          reject(error);
        });
    });

    const received = await frame;
    expect(received.event).toBe("mission.created");
    const payload = JSON.parse(received.data) as { kind: string; seq: number };
    expect(payload).toMatchObject({
      kind: "mission.created",
      seq: expect.any(Number),
    });
    console.info(
      `[live-server] GET /api/events (mission filter) SSE frame event=${received.event} seq=${payload.seq}`,
    );
    holder.current?.close();
  }, 20_000);

  it("opens the agent.delta SSE endpoint with a real 200 handshake", async () => {
    const client = new HiveApiClient({ baseUrl, token });
    const created = await client.createMission({ title: "F03 delta", goal: "F03 delta" });
    const status = await withTimeout(
      new Promise<number>((resolve, reject) => {
        client
          .streamMissionDeltas({
            missionId: created.mission.id,
            onOpen: resolve,
            onFrame: () => {},
          })
          .then((handle) => {
            handle.done.catch(() => {});
            handle.close();
          })
          .catch(reject);
      }),
      10_000,
      "delta SSE handshake",
    );
    expect(status).toBe(200);
    console.info(
      `[live-server] GET /api/missions/{id}/stream SSE handshake status=${status}`,
    );
  }, 20_000);
});

describe.skipIf(hasServer)("live Hive server (binary missing)", () => {
  it("skips when target/debug/hive-server.exe is absent", () => {
    expect(hasServer).toBe(false);
  });
});
