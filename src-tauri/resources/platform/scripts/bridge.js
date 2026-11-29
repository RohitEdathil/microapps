/**
 * microapps host bridge.
 *
 * READ-ONLY: this file is provided by the runtime. Do not edit, rename, move
 * or delete it. The runtime may replace it when the app is upgraded.
 *
 * Load it before the app's own scripts, then wait for the host:
 *
 *   const app = await window.microapps.ready;
 */
(function () {
  "use strict";

  // --- Protocol ---------------------------------------------------------

  const READY_MESSAGE = "microapps:ready";
  const INIT_MESSAGE = "microapps:init";
  const CONSOLE_MESSAGE = "microapps:console";

  const MAX_MESSAGE_LENGTH = 8000;
  const MAX_ARGUMENTS = 20;
  const CONSOLE_LEVELS = ["debug", "info", "log", "warn", "error"];

  /**
   * Metadata the host sends when it connects.
   *
   * @typedef {object} Microapp
   * @property {string} id
   * @property {string} name
   * @property {string} description
   */

  function postToHost(message) {
    window.parent.postMessage(message, "*");
  }

  // --- Handshake --------------------------------------------------------

  let resolveReady;

  /**
   * Resolves with the app metadata, or `null` when the page is opened outside
   * the runtime.
   *
   * @type {Promise<Microapp | null>}
   */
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
    if (!message || message.type !== INIT_MESSAGE) {
      return;
    }

    resolveReady(message.app ?? null);
  }

  window.addEventListener("message", onMessage);

  // --- Console capture --------------------------------------------------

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

  // --- Public API -------------------------------------------------------

  window.microapps = Object.freeze({ ready });

  // --- Bootstrap --------------------------------------------------------

  if (window.parent === window) {
    // Opened outside the runtime (for example, a plain browser preview).
    resolveReady(null);
    return;
  }

  // Announce early, and again once the page has fully loaded, in case the
  // host attached its listener after this script ran.
  announceReady();
  window.addEventListener("load", announceReady, { once: true });
  installConsoleCapture();
})();
