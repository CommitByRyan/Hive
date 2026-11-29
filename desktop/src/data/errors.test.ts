import { describe, expect, it } from "vitest";
import { ApiError, describeActionError } from "./errors";

describe("describeActionError", () => {
  it("shows HTTP status with an API error code", () => {
    expect(
      describeActionError(
        new ApiError(409, "mission_not_accepting_messages", "mission is terminal"),
      ),
    ).toBe("HTTP 409 · mission_not_accepting_messages");
  });

  it("does not invent an HTTP status for network errors", () => {
    expect(
      describeActionError(new ApiError(0, "network_error", "socket failed")),
    ).toBe("network_error");
  });

  it("falls back to an Error message", () => {
    expect(describeActionError(new Error("local failure"))).toBe("local failure");
  });
});
