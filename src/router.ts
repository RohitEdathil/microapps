import { createElement, useEffect, useState, type ComponentType } from "react";

import AppPage from "./pages/AppPage";
import ListPage from "./pages/ListPage";
import SessionPage from "./pages/SessionPage";

/**
 * Routing is hash-based, so Tauri's static asset serving never needs
 * server-side route handling.
 *
 * The URL fragment holds the route:
 *
 *   #/list
 *   #/app?appId=<app-id>
 *
 * The path selects the page from `routes`, and the query string is passed to
 * that page as string props.
 */
export type PageProps = Record<string, string>;

const routes: Record<string, ComponentType<PageProps>> = {
  "/list": ListPage,
  "/app": AppPage,
  "/session": SessionPage,
};

const DEFAULT_ROUTE = "/list";

function currentRoute(): string {
  return window.location.hash.slice(1) || DEFAULT_ROUTE;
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

      const props = Object.fromEntries(new URLSearchParams(query));
      return createElement(Page, props);
    },
  };
}
