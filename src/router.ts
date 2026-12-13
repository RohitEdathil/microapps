import { createElement, useEffect, useState, type ComponentType } from "react";

import AppPage from "./pages/AppPage";
import ListPage from "./pages/ListPage";
import SessionPage from "./pages/SessionPage";
import SettingsPage from "./pages/SettingsPage";

/**
 * Routing is hash-based, so Tauri's static asset serving never needs
 * server-side route handling.
 *
 */
export type PageProps = Record<string, string>;

const routes: Record<string, ComponentType<PageProps>> = {
  "/list": ListPage,
  "/app": AppPage,
  "/session": SessionPage,
  "/settings": SettingsPage,
};

const DEFAULT_ROUTE = "/list";

function currentRoute(): string {
  return window.location.hash.slice(1) || DEFAULT_ROUTE;
}

/**
 * Parses query parameters, keeping the first value of each key.
 */
export function parseQuery(query: string): PageProps {
  const props = new Map<string, string>();

  for (const [key, value] of new URLSearchParams(query)) {
    if (!props.has(key)) {
      props.set(key, value);
    }
  }

  return Object.fromEntries(props);
}

export function appRoute(appId: string): string {
  return `/app?${new URLSearchParams({ appId })}`;
}

export function useRouter() {
  const [route, setRoute] = useState(currentRoute);

  useEffect(() => {
    const onHashChange = () => setRoute(currentRoute());
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  return {
    getPage() {
      const [path, query] = route.split("?");
      const Page = routes[path];

      if (!Page) {
        return null;
      }

      return createElement(Page, { ...parseQuery(query), key: route });
    },
  };
}
