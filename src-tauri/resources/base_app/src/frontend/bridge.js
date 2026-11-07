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

  const READY_MESSAGE = "microapps:ready";
  const INIT_MESSAGE = "microapps:init";

  /**
   * Metadata the host sends when it connects.
   *
   * @typedef {object} Microapp
   * @property {string} id
   * @property {string} name
   * @property {string} description
   * @property {string[]} enabled_modules
   */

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
    window.parent.postMessage({ type: READY_MESSAGE }, "*");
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

  window.microapps = Object.freeze({ ready });

  if (window.parent === window) {
    // Opened outside the runtime (for example, a plain browser preview).
    resolveReady(null);
    return;
  }

  // Announce early, and again once the page has fully loaded, in case the
  // host attached its listener after this script ran.
  announceReady();
  window.addEventListener("load", announceReady, { once: true });
})();
