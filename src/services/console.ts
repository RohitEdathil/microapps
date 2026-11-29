import { invoke } from "@tauri-apps/api/core";

/** Console levels an app can emit. */
export type ConsoleLevel = "debug" | "info" | "log" | "warn" | "error";

/** One console event captured from an app. */
export interface ConsoleEvent {
  level: ConsoleLevel;
  message: string;
  timestamp: number;
}

const CONSOLE_LEVELS = new Set<ConsoleLevel>([
  "debug",
  "info",
  "log",
  "warn",
  "error",
]);
const MAX_MESSAGE_LENGTH = 8000;

/** Delay used to batch console events before reporting them. */
const FLUSH_DELAY_MS = 75;

/** Most events sent in one batch. */
const MAX_BATCH = 100;

/** Batches console events for one edit session. */
export class ConsoleReporter {
  private queue: ConsoleEvent[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private flushing = false;

  constructor(private readonly appId: string) {}

  /** Queues one event for the next batch. */
  push(event: ConsoleEvent) {
    this.queue.push(event);
    this.schedule();
  }

  /** Sends the queued events immediately. */
  async flush() {
    this.cancelTimer();

    if (this.flushing || this.queue.length === 0) {
      return;
    }

    this.flushing = true;
    const batch = this.queue.splice(0, MAX_BATCH);

    try {
      await invoke("report_console_events", {
        appId: this.appId,
        events: batch,
      });
    } catch {
      // Console reporting is best-effort and must not affect the app.
    } finally {
      this.flushing = false;
      this.schedule();
    }
  }

  /** Flushes anything still queued when the session window closes. */
  async dispose() {
    await this.flush();
  }

  private schedule() {
    if (this.timer !== null || this.flushing || this.queue.length === 0) {
      return;
    }

    this.timer = setTimeout(() => {
      this.timer = null;
      void this.flush();
    }, FLUSH_DELAY_MS);
  }

  private cancelTimer() {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }
}

/** Validates a console event from an untrusted app. */
export function parseConsoleEvent(value: unknown): ConsoleEvent | null {
  if (!value || typeof value !== "object") {
    return null;
  }

  const { level, message, timestamp } = value as Record<string, unknown>;

  if (typeof level !== "string" || !CONSOLE_LEVELS.has(level as ConsoleLevel)) {
    return null;
  }

  if (typeof message !== "string") {
    return null;
  }

  return {
    level: level as ConsoleLevel,
    message: message.slice(0, MAX_MESSAGE_LENGTH),
    timestamp: typeof timestamp === "number" ? timestamp : Date.now(),
  };
}
