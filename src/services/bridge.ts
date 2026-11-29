import type { App } from "./apps";
import { ConsoleReporter, parseConsoleEvent } from "./console";

/** Messages the host sends to the app. */
type HostMessage = { type: "microapps:init"; app: App };

/** Options for [`AppBridge`]. */
export interface AppBridgeOptions {
  /** Metadata sent to the app once it is ready. */
  app: App;
  /** Iframe the app runs in. */
  frame: HTMLIFrameElement;
  /** Buffers console events for the app's edit session when true. */
  reportConsole?: boolean;
}

const READY_MESSAGE = "microapps:ready";
const INIT_MESSAGE = "microapps:init";
const CONSOLE_MESSAGE = "microapps:console";

/** Host-side `postMessage` bridge for one app iframe. */
export class AppBridge {
  private readonly app: App;
  private readonly frame: HTMLIFrameElement;
  private readonly reporter: ConsoleReporter | null;

  constructor(options: AppBridgeOptions) {
    this.app = options.app;
    this.frame = options.frame;
    this.reporter = options.reportConsole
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

    const message = event.data as { type?: unknown; event?: unknown } | null;

    if (message?.type === CONSOLE_MESSAGE) {
      const consoleEvent = parseConsoleEvent(message.event);
      if (consoleEvent) {
        this.reporter?.push(consoleEvent);
      }
      return;
    }

    if (message?.type !== READY_MESSAGE) {
      return;
    }

    this.send({ type: INIT_MESSAGE, app: this.app });
  };

  private send(message: HostMessage) {
    this.frame.contentWindow?.postMessage(message, "*");
  }
}
