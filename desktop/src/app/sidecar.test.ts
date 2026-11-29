import { describe, expect, it, vi } from "vitest";
import { createSidecarStartCoordinator, type SidecarState } from "./sidecar";

const runningSidecar: SidecarState = {
  status: "running",
  executable_path: null,
  data_dir: null,
  port: 12345,
  base_url: "http://127.0.0.1:12345",
  token_configured: true,
  last_error: null,
};

describe("createSidecarStartCoordinator", () => {
  it("deduplicates concurrent starts", async () => {
    let calls = 0;
    let release: (() => void) | undefined;
    const start = vi.fn(async () => {
      calls += 1;
      await new Promise<void>((resolve) => {
        release = resolve;
      });
      return runningSidecar;
    });
    const coordinate = createSidecarStartCoordinator();

    const first = coordinate(start);
    const second = coordinate(start);
    release?.();

    await expect(first).resolves.toBe(runningSidecar);
    await expect(second).resolves.toBe(runningSidecar);
    expect(calls).toBe(1);
  });

  it("allows a retry after failure", async () => {
    let calls = 0;
    const start = vi.fn(async () => {
      calls += 1;
      if (calls === 1) {
        throw new Error("start failed");
      }
      return runningSidecar;
    });
    const coordinate = createSidecarStartCoordinator();

    await expect(coordinate(start)).rejects.toThrow("start failed");
    await expect(coordinate(start)).resolves.toBe(runningSidecar);
    expect(calls).toBe(2);
  });
});
