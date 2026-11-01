import { useEffect, useState } from "react";

const DEFAULT_ROUTE = "/";

function currentRoute(): string {
  return window.location.hash.slice(1) || DEFAULT_ROUTE;
}

/**
 * Minimal hash-based router.
 *
 * Hash routes work with Tauri's static asset serving, so navigating never
 * needs server-side route handling.
 */
export function useRoute(): string {
  const [route, setRoute] = useState(currentRoute);

  useEffect(() => {
    const onHashChange = () => setRoute(currentRoute());
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  return route;
}

/** Navigates to a route, e.g. `navigate("/apps/first-app")`. */
export function navigate(route: string): void {
  window.location.hash = route;
}
