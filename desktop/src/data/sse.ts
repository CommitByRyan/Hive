import {
  ApiAbortError,
  ApiError,
  ApiNetworkError,
  isAbortError,
  parseErrorPayload,
} from "./errors";
import type { SseFrame } from "./types";

export type FetchLike = (
  input: string | URL | Request,
  init?: RequestInit,
) => Promise<Response>;

export interface SseHandle {
  status: number;
  done: Promise<void>;
  close: () => void;
}

export interface SseConnectOptions {
  url: string;
  headers?: Record<string, string>;
  fetchImpl: FetchLike;
  signal?: AbortSignal;
  onOpen?: (status: number) => void;
  onFrame: (frame: SseFrame) => void;
}

/**
 * Incremental SSE frame parser. Handles CRLF/CR/LF separators, multi-line
 * `data:` fields, comments and frames split across reads.
 */
export class SseParser {
  #buffer = "";
  #onFrame: (frame: SseFrame) => void;

  constructor(onFrame: (frame: SseFrame) => void) {
    this.#onFrame = onFrame;
  }

  push(chunk: string): void {
    this.#buffer += chunk;
    this.#drain(false);
  }

  end(): void {
    this.#drain(true);
  }

  #drain(final: boolean): void {
    for (;;) {
      const match = /\r?\n\r?\n/.exec(this.#buffer);
      if (!match || match.index === undefined) {
        break;
      }
      const raw = this.#buffer.slice(0, match.index);
      this.#buffer = this.#buffer.slice(match.index + match[0].length);
      this.#emit(raw);
    }
    if (final) {
      const raw = this.#buffer;
      this.#buffer = "";
      if (raw.trim() !== "") {
        this.#emit(raw);
      }
    }
  }

  #emit(raw: string): void {
    let event = "message";
    let id: string | undefined;
    let retry: number | undefined;
    const data: string[] = [];
    for (const line of raw.split(/\r\n|\n|\r/)) {
      if (!line || line.startsWith(":")) {
        continue;
      }
      const colon = line.indexOf(":");
      const field = colon === -1 ? line : line.slice(0, colon);
      let value = colon === -1 ? "" : line.slice(colon + 1);
      if (value.startsWith(" ")) {
        value = value.slice(1);
      }
      switch (field) {
        case "id":
          id = value;
          break;
        case "event":
          event = value || "message";
          break;
        case "data":
          data.push(value);
          break;
        case "retry": {
          const parsed = Number(value);
          if (Number.isFinite(parsed)) {
            retry = parsed;
          }
          break;
        }
        default:
          break;
      }
    }
    if (data.length === 0) {
      return;
    }
    this.#onFrame({ id, event, data: data.join("\n"), retry });
  }
}

/**
 * Opens an SSE stream with fetch (not EventSource) so `Authorization` can be
 * attached without putting the token in the URL. Resolves once response headers
 * arrive; frame delivery happens through `onFrame`.
 */
export async function connectSseStream(options: SseConnectOptions): Promise<SseHandle> {
  if (options.signal?.aborted) {
    throw new ApiAbortError();
  }
  const controller = new AbortController();
  const abortFromCaller = () => controller.abort();
  options.signal?.addEventListener("abort", abortFromCaller, { once: true });

  let response: Response;
  try {
    response = await options.fetchImpl(options.url, {
      method: "GET",
      headers: {
        Accept: "text/event-stream",
        ...options.headers,
      },
      signal: controller.signal,
      cache: "no-store",
    });
  } catch (error) {
    options.signal?.removeEventListener("abort", abortFromCaller);
    if (options.signal?.aborted || isAbortError(error)) {
      throw new ApiAbortError();
    }
    throw new ApiNetworkError(
      error instanceof Error ? error.message : String(error),
    );
  }

  if (!response.ok) {
    const text = await response.text().catch(() => "");
    options.signal?.removeEventListener("abort", abortFromCaller);
    throw parseErrorPayload(response.status, text);
  }

  options.onOpen?.(response.status);
  const reader = response.body?.getReader();
  const decoder = new TextDecoder();
  const parser = new SseParser(options.onFrame);

  const done = (async () => {
    if (!reader) {
      options.signal?.removeEventListener("abort", abortFromCaller);
      return;
    }
    try {
      for (;;) {
        const result = await reader.read();
        if (result.done) {
          break;
        }
        if (result.value) {
          parser.push(decoder.decode(result.value, { stream: true }));
        }
      }
      parser.push(decoder.decode());
      parser.end();
    } catch (error) {
      if (controller.signal.aborted || options.signal?.aborted) {
        return;
      }
      if (error instanceof ApiError) {
        throw error;
      }
      throw new ApiNetworkError(
        error instanceof Error ? error.message : String(error),
      );
    } finally {
      options.signal?.removeEventListener("abort", abortFromCaller);
      try {
        reader.releaseLock();
      } catch {
        // Reader already released by the stream teardown.
      }
    }
  })();

  return {
    status: response.status,
    done,
    close: () => controller.abort(),
  };
}
