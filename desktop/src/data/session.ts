import type {
  DeltaStreamOptions,
  EventStreamOptions,
  MissionQuery,
  TranscriptQuery,
} from "./http";
import type { SseHandle } from "./sse";
import { InMemoryStore } from "./store";
import type {
  MissionDetailResponse,
  TranscriptResponse,
} from "./types";
import type { SseFrame } from "./types";

export interface MissionDataSource {
  getMission(
    missionId: string,
    query?: MissionQuery,
    signal?: AbortSignal,
  ): Promise<MissionDetailResponse>;
  transcript(
    missionId: string,
    query?: TranscriptQuery,
    signal?: AbortSignal,
  ): Promise<TranscriptResponse>;
  streamEvents(options: EventStreamOptions): Promise<SseHandle>;
  streamMissionDeltas(options: DeltaStreamOptions): Promise<SseHandle>;
}

export interface MissionSessionOptions {
  reconnectDelayMs?: number;
  maxReconnectDelayMs?: number;
  transcriptPageSize?: number;
}

type StreamKind = "events" | "delta";

/**
 * Owns the two independent cursors:
 * - persisted `/api/events` resumes from `lastSeq` (with a full resync first);
 * - ephemeral `agent.delta` never uses a cursor: disconnect triggers a
 *   transcript re-pull, then a fresh subscription.
 */
export class MissionSession {
  #api: MissionDataSource;
  #store: InMemoryStore;
  #missionId: string | null = null;
  #controller = new AbortController();
  #closed = false;
  #events: SseHandle | null = null;
  #deltas: SseHandle | null = null;
  #timers: Record<StreamKind, ReturnType<typeof setTimeout> | null> = {
    events: null,
    delta: null,
  };
  #resync: Promise<void> | null = null;
  #delay: number;
  #initialDelay: number;
  #maxDelay: number;
  #pageSize: number;
  #lagged = { events: false, delta: false };

  constructor(
    api: MissionDataSource,
    store: InMemoryStore,
    options: MissionSessionOptions = {},
  ) {
    this.#api = api;
    this.#store = store;
    this.#initialDelay = options.reconnectDelayMs ?? 500;
    this.#maxDelay = options.maxReconnectDelayMs ?? 5_000;
    this.#pageSize = options.transcriptPageSize ?? 50;
    this.#delay = this.#initialDelay;
  }

  get missionId(): string | null {
    return this.#missionId;
  }

  async start(missionId: string): Promise<void> {
    if (this.#closed) {
      return;
    }
    this.#missionId = missionId;
    this.#store.setActiveMission(missionId);
    this.#store.setStatus("loading");
    this.#store.setConnection("connecting");
    try {
      await this.#reload();
      this.#store.setStatus("ready");
    } catch (error) {
      if (!this.#closed) {
        this.#store.setError(error);
      }
      return;
    }
    void this.#connect("events");
    void this.#connect("delta");
  }

  async refresh(): Promise<void> {
    await this.#resyncOnce();
  }

  async refreshTranscript(): Promise<void> {
    if (!this.#missionId) {
      return;
    }
    const page = await this.#api.transcript(
      this.#missionId,
      { turn_limit: this.#pageSize, turn_offset: 0 },
      this.#controller.signal,
    );
    this.#store.setTranscript(page);
  }

  async loadMoreTranscript(): Promise<boolean> {
    const transcript = this.#store.getSnapshot().transcript;
    if (!this.#missionId || !transcript?.has_more) {
      return false;
    }
    const offset = transcript.next_turn_offset ?? transcript.turns.length;
    const page = await this.#api.transcript(
      this.#missionId,
      { turn_limit: this.#pageSize, turn_offset: offset },
      this.#controller.signal,
    );
    this.#store.appendTranscriptPage(page);
    return true;
  }

  close(): void {
    this.#closed = true;
    this.#controller.abort();
    this.#events?.close();
    this.#deltas?.close();
    this.#events = null;
    this.#deltas = null;
    for (const kind of ["events", "delta"] as const) {
      const timer = this.#timers[kind];
      if (timer !== null) {
        clearTimeout(timer);
        this.#timers[kind] = null;
      }
    }
    this.#store.setConnection("idle");
  }

  async #reload(): Promise<void> {
    if (!this.#missionId) {
      return;
    }
    const [detail, transcript] = await Promise.all([
      this.#api.getMission(this.#missionId, {}, this.#controller.signal),
      this.#api.transcript(
        this.#missionId,
        { turn_limit: this.#pageSize, turn_offset: 0 },
        this.#controller.signal,
      ),
    ]);
    this.#store.applyMissionDetail(detail);
    this.#store.setTranscript(transcript);
  }

  #resyncOnce(): Promise<void> {
    if (!this.#resync) {
      this.#resync = this.#reload()
        .then(() => {
          this.#store.clearError();
        })
        .finally(() => {
          this.#resync = null;
        });
    }
    return this.#resync;
  }

  async #connect(kind: StreamKind): Promise<void> {
    if (this.#closed || !this.#missionId) {
      return;
    }
    this.#store.setConnection(kind === "events" ? "connecting" : "reconnecting");
    const missionId = this.#missionId;
    let handle: SseHandle | null = null;
    try {
      if (kind === "events") {
        handle = await this.#api.streamEvents({
          missionId,
          afterSeq: this.#store.getSnapshot().lastSeq,
          signal: this.#controller.signal,
          onOpen: () => {
            this.#store.setConnection("open");
            this.#delay = this.#initialDelay;
          },
          onFrame: (frame) => this.#onEventFrame(frame, () => handle),
        });
        this.#events = handle;
      } else {
        handle = await this.#api.streamMissionDeltas({
          missionId,
          signal: this.#controller.signal,
          onOpen: () => {
            this.#store.setConnection("open");
            this.#delay = this.#initialDelay;
          },
          onFrame: (frame) => this.#onDeltaFrame(frame),
        });
        this.#deltas = handle;
      }
      handle.done
        .then(() => {
          if (!this.#closed) {
            this.#scheduleReconnect(kind);
          }
        })
        .catch((error: unknown) => {
          if (!this.#closed) {
            this.#store.setError(error);
            this.#scheduleReconnect(kind);
          }
        });
      if ((kind === "events" && this.#lagged.events) || (kind === "delta" && this.#lagged.delta)) {
        this.#lagged[kind] = false;
        handle.close();
        this.#scheduleReconnect(kind);
      }
    } catch (error) {
      if (this.#closed) {
        return;
      }
      this.#store.setError(error);
      this.#scheduleReconnect(kind);
    }
  }

  #onEventFrame(frame: SseFrame, current: () => SseHandle | null): void {
    if (frame.event === "hive.lagged") {
      this.#lagged.events = true;
      current()?.close();
      this.#scheduleReconnect("events");
      return;
    }
    let envelope;
    try {
      envelope = JSON.parse(frame.data) as Parameters<InMemoryStore["applyEvent"]>[0];
    } catch {
      return;
    }
    this.#store.applyEvent(envelope);
  }

  #onDeltaFrame(frame: SseFrame): void {
    if (frame.event === "agent.delta.lagged") {
      void this.#resyncOnce().catch((error: unknown) => {
        if (!this.#closed) {
          this.#store.setError(error);
        }
      });
      return;
    }
    let delta;
    try {
      delta = JSON.parse(frame.data) as Parameters<InMemoryStore["applyDelta"]>[0];
    } catch {
      return;
    }
    this.#store.applyDelta(delta);
  }

  #scheduleReconnect(kind: StreamKind): void {
    if (this.#closed) {
      return;
    }
    this.#store.setConnection("reconnecting");
    if (this.#timers[kind] !== null) {
      return;
    }
    const delay = this.#delay;
    this.#delay = Math.min(this.#maxDelay, Math.max(this.#initialDelay, delay * 2));
    this.#timers[kind] = setTimeout(() => {
      this.#timers[kind] = null;
      void this.#resyncAndReconnect(kind);
    }, delay);
  }

  async #resyncAndReconnect(kind: StreamKind): Promise<void> {
    if (this.#closed) {
      return;
    }
    try {
      await this.#resyncOnce();
    } catch (error) {
      if (!this.#closed) {
        this.#store.setError(error);
        this.#scheduleReconnect(kind);
      }
      return;
    }
    if (this.#closed) {
      return;
    }
    this.#delay = this.#initialDelay;
    void this.#connect(kind);
  }
}

