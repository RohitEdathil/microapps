/** microapps host bridge; load before app scripts. */
(function () {
  "use strict";

  // Protocol

  const READY_MESSAGE = "microapps:ready";
  const INIT_MESSAGE = "microapps:init";
  const CONSOLE_MESSAGE = "microapps:console";
  const REQUEST_MESSAGE = "microapps:request";
  const RESPONSE_MESSAGE = "microapps:response";
  const ERROR_MESSAGE = "microapps:error";

  const MAX_MESSAGE_LENGTH = 8000;
  const MAX_ARGUMENTS = 20;
  const CONSOLE_LEVELS = ["debug", "info", "log", "warn", "error"];

  const isRuntime = window.parent !== window;
  const pending = new Map();
  let nextRequestId = 0;

  /** @typedef {{ id: string, name: string, description: string }} Microapp */

  function postToHost(message) {
    window.parent.postMessage(message, "*");
  }

  // Host requests

  function request(method, params) {
    if (!isRuntime) {
      return Promise.reject(
        new Error("Host requests require the microapps runtime."),
      );
    }

    return new Promise((resolve, reject) => {
      const id = `request-${++nextRequestId}`;
      pending.set(id, { resolve, reject });

      try {
        postToHost({ type: REQUEST_MESSAGE, id, method, params });
      } catch (error) {
        pending.delete(id);
        reject(error);
      }
    });
  }

  // Handshake

  let resolveReady;

  /** @type {Promise<Microapp | null>} App metadata, or `null` outside the runtime. */
  const ready = new Promise((resolve) => {
    resolveReady = resolve;
  });

  function announceReady() {
    postToHost({ type: READY_MESSAGE });
  }

  function onMessage(event) {
    // Only the host frame is trusted.
    if (event.source !== window.parent) {
      return;
    }

    const message = event.data;

    if (message?.type === INIT_MESSAGE) {
      resolveReady(message.app ?? null);
      return;
    }

    if (
      !message ||
      typeof message.id !== "string" ||
      (message.type !== RESPONSE_MESSAGE && message.type !== ERROR_MESSAGE)
    ) {
      return;
    }

    const entry = pending.get(message.id);
    if (!entry) {
      return;
    }

    pending.delete(message.id);

    if (message.type === ERROR_MESSAGE) {
      entry.reject(new Error(String(message.error || "Host request failed.")));
    } else {
      entry.resolve(message.result);
    }
  }

  window.addEventListener("message", onMessage);

  // Console capture

  function formatValue(value, depth = 0, seen = new WeakSet()) {
    if (typeof value === "string") {
      return value;
    }

    if (value instanceof Error) {
      return value.stack || `${value.name}: ${value.message}`;
    }

    if (typeof value === "function") {
      return `[Function ${value.name || "anonymous"}]`;
    }

    if (typeof value === "bigint") {
      return `${value}n`;
    }

    if (value === null || typeof value !== "object") {
      return String(value);
    }

    if (depth >= 2) {
      return "…";
    }

    if (typeof Node !== "undefined" && value instanceof Node) {
      return value.nodeType === Node.ELEMENT_NODE
        ? value.outerHTML
        : value.textContent;
    }

    if (seen.has(value)) {
      return "[Circular]";
    }
    seen.add(value);

    if (Array.isArray(value)) {
      return `[${value
        .map((item) => formatValue(item, depth + 1, seen))
        .join(", ")}]`;
    }

    return `{${Object.entries(value)
      .map(([key, item]) => `${key}: ${formatValue(item, depth + 1, seen)}`)
      .join(", ")}}`;
  }

  function formatValueSafely(value) {
    try {
      return formatValue(value);
    } catch {
      return "[Unserializable]";
    }
  }

  function formatArguments(args) {
    return args
      .slice(0, MAX_ARGUMENTS)
      .map((arg) => formatValueSafely(arg))
      .join(" ")
      .slice(0, MAX_MESSAGE_LENGTH);
  }

  function reportConsole(level, args) {
    try {
      postToHost({
        type: CONSOLE_MESSAGE,
        event: {
          level,
          message: formatArguments(args),
          timestamp: Date.now(),
        },
      });
    } catch {
      // Console capture is best-effort and must never break the app.
    }
  }

  function installConsoleCapture() {
    for (const level of CONSOLE_LEVELS) {
      try {
        const original = console[level];

        if (typeof original !== "function") {
          continue;
        }

        console[level] = function (...args) {
          reportConsole(level, args);
          return original.apply(this, args);
        };
      } catch {
        // Skip a console method that cannot be replaced.
      }
    }

    window.addEventListener("error", (event) => {
      reportConsole("error", [event.error ?? event.message]);
    });

    window.addEventListener("unhandledrejection", (event) => {
      reportConsole("error", [event.reason]);
    });
  }

  // Public API

  window.microapps = Object.freeze({ ready });

  // Internal channel for runtime platform scripts loaded after this one.
  Object.defineProperty(window, "__microappsHost", {
    value: Object.freeze({ isRuntime, request }),
  });

  // Bootstrap

  if (window.parent === window) {
    // Opened outside the runtime (for example, a plain browser preview).
    resolveReady(null);
    return;
  }

  // Announce now and after load in case the host attached late.
  announceReady();
  window.addEventListener("load", announceReady, { once: true });
  installConsoleCapture();
})();
