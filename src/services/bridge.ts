import type { App } from "./apps";

/** Messages the host sends to the app. */
type HostMessage = { type: "microapps:init"; app: App };

const READY_MESSAGE = "microapps:ready";
const INIT_MESSAGE = "microapps:init";

/**
 * Host side of the `postMessage` bridge with a single app iframe.
 *
 * Create the bridge before the iframe exists so an early
 * `microapps:ready` from the app can never be missed. The app is untrusted:
 * messages are accepted only when they come from the attached iframe.
 */
export class AppBridge {
  private frame: HTMLIFrameElement | null = null;
  private app: App | null = null;

  constructor() {
    window.addEventListener("message", this.onMessage);
  }

  /** Attaches the iframe the app runs in. Pass `null` when it unmounts. */
  attach(frame: HTMLIFrameElement | null) {
    this.frame = frame;
  }

  /** Sets the metadata sent to the app once the app is ready. */
  setApp(app: App | null) {
    this.app = app;
  }

  /** Stops listening for messages from the app. */
  dispose() {
    window.removeEventListener("message", this.onMessage);
    this.frame = null;
    this.app = null;
  }

  private readonly onMessage = (event: MessageEvent) => {
    if (!this.frame || event.source !== this.frame.contentWindow) {
      return;
    }

    const message = event.data as { type?: unknown } | null;
    if (message?.type !== READY_MESSAGE || !this.app) {
      return;
    }

    this.send({ type: INIT_MESSAGE, app: this.app });
  };

  private send(message: HostMessage) {
    this.frame?.contentWindow?.postMessage(message, "*");
  }
}
