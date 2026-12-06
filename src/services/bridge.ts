import type { App } from "./apps";
import { ConsoleReporter, parseConsoleEvent } from "./console";
import { executeDatabaseRequest } from "./database";
import { executeHttpRequest } from "./network";

/** Messages the host sends to the app. */
type HostMessage =
  | { type: "microapps:init"; app: App }
  | { type: "microapps:response"; id: string; result: unknown }
  | { type: "microapps:error"; id: string; error: string };

/** Handles one request namespace, such as `database`. */
type RequestHandler = (
  appId: string,
  session: boolean,
  method: string,
  params: unknown,
) => Promise<unknown>;

/** Options for [`AppBridge`]. */
export interface AppBridgeOptions {
  /** Metadata sent to the app once it is ready. */
  app: App;
  /** Iframe the app runs in. */
  frame: HTMLIFrameElement;
  /** Runs the app in edit mode. */
  editSession?: boolean;
}

const READY_MESSAGE = "microapps:ready";
const INIT_MESSAGE = "microapps:init";
const CONSOLE_MESSAGE = "microapps:console";
const REQUEST_MESSAGE = "microapps:request";
const RESPONSE_MESSAGE = "microapps:response";
const ERROR_MESSAGE = "microapps:error";

const REQUEST_HANDLERS: Record<string, RequestHandler> = {
  database: executeDatabaseRequest,
  network: executeHttpRequest,
};

/** Host-side `postMessage` bridge for one app iframe. */
export class AppBridge {
  private readonly app: App;
  private readonly frame: HTMLIFrameElement;
  private readonly reporter: ConsoleReporter | null;
  private readonly editSession: boolean;
  private announced = false;

  constructor(options: AppBridgeOptions) {
    this.app = options.app;
    this.frame = options.frame;
    this.editSession = options.editSession ?? false;
    this.reporter = this.editSession
      ? new ConsoleReporter(options.app.id)
      : null;

    window.addEventListener("message", this.onMessage);
  }

  /** Stops listening for messages from the app. */
  dispose() {
    window.removeEventListener("message", this.onMessage);

    if (this.reporter) {
      void this.reporter.dispose();
    }
  }

  private readonly onMessage = (event: MessageEvent) => {
    if (event.source !== this.frame.contentWindow) {
      return;
    }

    const message = event.data as {
      type?: unknown;
      event?: unknown;
      id?: unknown;
      method?: unknown;
      params?: unknown;
    } | null;

    if (message?.type === CONSOLE_MESSAGE) {
      const consoleEvent = parseConsoleEvent(message.event);
      if (consoleEvent) {
        this.reporter?.push(consoleEvent);
      }
      return;
    }

    if (message?.type === REQUEST_MESSAGE) {
      void this.handleRequest(message);
      return;
    }

    if (message?.type !== READY_MESSAGE) {
      return;
    }

    if (!this.announced && this.reporter) {
      this.announced = true;
      this.reporter.push({
        level: "info",
        message: "App reloaded; console capture is active.",
        timestamp: Date.now(),
      });
    }

    this.send({ type: INIT_MESSAGE, app: this.app });
  };

  private async handleRequest(message: {
    id?: unknown;
    method?: unknown;
    params?: unknown;
  }) {
    if (typeof message.id !== "string" || typeof message.method !== "string") {
      return;
    }

    const separator = message.method.indexOf(".");
    const namespace =
      separator === -1 ? "" : message.method.slice(0, separator);
    const method = message.method.slice(separator + 1);
    const handler = REQUEST_HANDLERS[namespace];

    try {
      if (!handler || !method) {
        throw new Error(`unknown host request \`${message.method}\``);
      }

      const result = await handler(
        this.app.id,
        this.editSession,
        method,
        message.params,
      );
      this.send({ type: RESPONSE_MESSAGE, id: message.id, result });
    } catch (error) {
      this.send({
        type: ERROR_MESSAGE,
        id: message.id,
        error: error instanceof Error ? error.message : String(error),
      });
    }
  }

  private send(message: HostMessage) {
    this.frame.contentWindow?.postMessage(message, "*");
  }
}
