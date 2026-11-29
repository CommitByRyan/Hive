export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: unknown;

  constructor(status: number, code: string, message: string, details: unknown = {}) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export class ApiTimeoutError extends ApiError {
  constructor(timeoutMs: number) {
    super(0, "timeout", `request timed out after ${timeoutMs} ms`);
    this.name = "ApiTimeoutError";
  }
}

export class ApiAbortError extends ApiError {
  constructor() {
    super(0, "aborted", "request was aborted");
    this.name = "ApiAbortError";
  }
}

export class ApiNetworkError extends ApiError {
  constructor(message: string) {
    super(0, "network_error", message);
    this.name = "ApiNetworkError";
  }
}

export function isAbortError(error: unknown): boolean {
  return (
    error instanceof Error &&
    (error.name === "AbortError" || error.name === "APIUserAbortError")
  );
}

export function describeActionError(error: unknown): string {
  if (error instanceof ApiError && error.status > 0) {
    return `HTTP ${error.status} · ${error.code}`;
  }
  if (error instanceof ApiError) {
    return error.code;
  }
  return error instanceof Error ? error.message : String(error);
}

export function parseErrorPayload(
  status: number,
  text: string,
  fallbackMessage?: string,
): ApiError {
  let body: unknown;
  try {
    body = text ? JSON.parse(text) : undefined;
  } catch {
    body = undefined;
  }
  if (
    body &&
    typeof body === "object" &&
    "error" in body &&
    body.error &&
    typeof body.error === "object"
  ) {
    const envelope = body.error as {
      code?: unknown;
      message?: unknown;
      details?: unknown;
    };
    const code = typeof envelope.code === "string" ? envelope.code : `http_${status}`;
    const message =
      typeof envelope.message === "string"
        ? envelope.message
        : fallbackMessage ?? `request failed with status ${status}`;
    return new ApiError(status, code, message, envelope.details ?? {});
  }
  if (
    body &&
    typeof body === "object" &&
    "snapshot_required" in body &&
    (body as { snapshot_required?: unknown }).snapshot_required === true
  ) {
    return new ApiError(
      status,
      "snapshot_required",
      "event cursor predates the retained window",
      body,
    );
  }
  return new ApiError(
    status,
    `http_${status}`,
    fallbackMessage ?? `request failed with status ${status}`,
  );
}
