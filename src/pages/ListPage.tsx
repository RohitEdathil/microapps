import { useEffect, useState } from "react";

import { appRoute } from "../router";
import { listApps, type App } from "../services/apps";
import "./ListPage.css";

function ListPage() {
  const [apps, setApps] = useState<App[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    listApps()
      .then(setApps)
      .catch((error) => setError(String(error)))
      .finally(() => setLoading(false));
  }, []);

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
        <div className="status-card status-card-error">
          <h1>Couldn’t load apps</h1>
          <p>{error}</p>
        </div>
      </main>
    );
  }

  return (
    <main className="page">
      <header className="page-header">
        <h1>Your microapps</h1>
      </header>

      {apps.length === 0 ? (
        <section className="empty-state">
          <h2>No apps found</h2>
          <p>Add an app to your data directory to see it here.</p>
        </section>
      ) : (
        <ul className="app-grid">
          {apps.map((app) => (
            <li key={app.id}>
              <a className="app-card" href={`#${appRoute(app.id)}`}>
                <div className="app-card-header">
                  <h2>{app.name}</h2>
                </div>

                <p className="app-description">
                  {app.description || "No description provided."}
                </p>

                {app.enabled_modules.length > 0 && (
                  <ul className="module-list" aria-label="Enabled modules">
                    {app.enabled_modules.map((module) => (
                      <li key={module} className="module-pill">
                        {module}
                      </li>
                    ))}
                  </ul>
                )}
              </a>
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}

export default ListPage;
