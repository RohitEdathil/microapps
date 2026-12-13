import { useCallback, useEffect, useState } from "react";

import Button from "../../components/Button";
import ErrorState from "../../components/ErrorState";
import { PlusIcon } from "../../icons";
import { appRoute } from "../../router";
import {
  listApps,
  openAppWindow,
  openSettingsWindow,
  type App,
  type AppSortColumn,
} from "../../services/apps";
import { useBindControlEvent } from "../../services/ui_events";
import { formatLastViewed } from "../../utils/date_utils";
import AppCardMenu from "./components/AppCardMenu";
import AppToolbar from "./components/AppToolbar";
import ConnectMcpPopover from "./components/ConnectMcpPopover";
import CreateAppDialog from "./components/CreateAppDialog";
import DeleteAppDialog from "./components/DeleteAppDialog";
import ExportAppDialog from "./components/ExportAppDialog";
import MoreMenu from "./components/MoreMenu";
import "./ListPage.css";

function ListPage() {
  const [apps, setApps] = useState<App[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [query, setQuery] = useState("");
  const [sortColumn, setSortColumn] = useState<AppSortColumn>("name");
  const [sortDescending, setSortDescending] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [connectOpen, setConnectOpen] = useState(false);
  const [editingApp, setEditingApp] = useState<App | null>(null);
  const [pendingDelete, setPendingDelete] = useState<App | null>(null);
  const [exportingApp, setExportingApp] = useState<App | null>(null);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        const loadedApps = await listApps(query, sortColumn, sortDescending);

        if (!cancelled) {
          setApps(loadedApps);
          setError(null);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(String(cause));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, [reloadToken, query, sortColumn, sortDescending]);

  const reloadApps = useCallback(() => {
    setReloadToken((token) => token + 1);
  }, []);

  // Apps open in their own windows, so refresh view times and metadata when
  // the library window comes back to the foreground.
  useEffect(() => {
    const handleFocus = () => {
      setReloadToken((token) => token + 1);
    };

    window.addEventListener("focus", handleFocus);
    return () => window.removeEventListener("focus", handleFocus);
  }, []);

  // MCP changes happen outside this window, so the backend asks for a refresh.
  useBindControlEvent({ refreshListPage: reloadApps });

  const handleSaved = useCallback(() => {
    reloadApps();
  }, [reloadApps]);

  const handleDeleted = useCallback(() => {
    setPendingDelete(null);
    reloadApps();
  }, [reloadApps]);

  if (loading) {
    return (
      <main className="page">
        <div className="status-card">
          <span className="spinner" aria-hidden="true" />
          <p>Loading apps…</p>
        </div>
      </main>
    );
  }

  if (error) {
    return (
      <main className="page">
        <ErrorState
          variant="card"
          title="Couldn’t load apps"
          message={error}
        />
      </main>
    );
  }

  return (
    <main className="page">
      <header className="page-header">
        <h1>Your microapps</h1>
        <div className="page-header-actions">
          <MoreMenu onImported={reloadApps} />
          <ConnectMcpPopover
            open={connectOpen}
            onOpenChange={setConnectOpen}
          />
          <Button variant="primary" onClick={() => setCreateOpen(true)}>
            <PlusIcon />
            New app
          </Button>
        </div>
      </header>

      <AppToolbar
        query={query}
        onQueryChange={setQuery}
        sortColumn={sortColumn}
        sortDescending={sortDescending}
        onSortChange={(column, descending) => {
          setSortColumn(column);
          setSortDescending(descending);
        }}
      />

      {apps.length === 0 ? (
        query === "" ? (
          <section className="empty-state">
            <h2>No apps found</h2>
            <p>Create your first app to get started.</p>
          </section>
        ) : (
          <section className="empty-state">
            <h2>No matching apps</h2>
            <p>No apps match your search.</p>
            <Button onClick={() => setQuery("")}>Clear search</Button>
          </section>
        )
      ) : (
        <ul className="app-grid">
          {apps.map((app) => (
            <li key={app.id}>
              <div className="app-card">
                <a
                  className="app-card-link"
                  href={`#${appRoute(app.id)}`}
                  onClick={(event) => {
                    event.preventDefault();
                    void openAppWindow(app.id);
                  }}
                >
                  <div className="app-card-banner" aria-hidden="true">
                    {app.banner_url !== null && (
                      <img
                        src={app.banner_url}
                        alt=""
                        loading="lazy"
                        draggable={false}
                      />
                    )}
                  </div>

                  <div className="app-card-body">
                    <h2>{app.name}</h2>
                    <p className="app-description">
                      {app.description || "No description provided."}
                    </p>
                    <p className="app-last-viewed">
                      <time
                        dateTime={
                          app.last_viewed_at === null
                            ? undefined
                            : new Date(app.last_viewed_at).toISOString()
                        }
                        title={
                          app.last_viewed_at === null
                            ? undefined
                            : new Date(app.last_viewed_at).toLocaleString()
                        }
                      >
                        {formatLastViewed(app.last_viewed_at)}
                      </time>
                    </p>
                  </div>
                </a>

                <AppCardMenu
                  appName={app.name}
                  onSettings={() => void openSettingsWindow(app.id)}
                  onRename={() => setEditingApp(app)}
                  onExport={() => setExportingApp(app)}
                  onDelete={() => setPendingDelete(app)}
                />
              </div>
            </li>
          ))}
        </ul>
      )}

      <CreateAppDialog
        open={createOpen || editingApp !== null}
        app={editingApp}
        onClose={() => {
          setCreateOpen(false);
          setEditingApp(null);
        }}
        onSaved={handleSaved}
      />

      <DeleteAppDialog
        app={pendingDelete}
        onClose={() => setPendingDelete(null)}
        onDeleted={handleDeleted}
      />

      <ExportAppDialog
        app={exportingApp}
        onClose={() => setExportingApp(null)}
      />
    </main>
  );
}

export default ListPage;
