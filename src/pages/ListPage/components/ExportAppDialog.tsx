import { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import Dialog, { type DialogAction } from "../../../components/Dialog";
import ErrorState from "../../../components/ErrorState";
import Switch from "../../../components/Switch";
import { useToast } from "../../../components/Toast";
import type { App } from "../../../services/apps";
import {
  PACKAGE_EXTENSION,
  PACKAGE_FILTER,
  exportApp,
  packageFileName,
} from "../../../services/packages";
import "./ExportAppDialog.css";

interface ExportAppDialogProps {
  app: App | null;
  onClose: () => void;
}

function ExportAppDialog({ app, onClose }: ExportAppDialogProps) {
  const { showToast } = useToast();
  const [includeData, setIncludeData] = useState(false);
  const [includeSecrets, setIncludeSecrets] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Start each export with data and secrets off.
  useEffect(() => {
    if (!app) {
      return;
    }

    setIncludeData(false);
    setIncludeSecrets(false);
    setExporting(false);
    setError(null);
  }, [app]);

  function handleIncludeDataChange(checked: boolean) {
    setIncludeData(checked);

    if (!checked) {
      setIncludeSecrets(false);
    }
  }

  async function handleExport() {
    if (!app || exporting) {
      return;
    }

    setExporting(true);
    setError(null);

    try {
      const destination = await save({
        defaultPath: packageFileName(app.name),
        filters: [PACKAGE_FILTER],
      });

      if (destination === null) {
        return;
      }

      await exportApp(app.id, includeData, includeSecrets, destination);
      showToast(`Exported ${app.name}.`);
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setExporting(false);
    }
  }

  const primaryAction: DialogAction = {
    text: exporting ? "Exporting…" : "Export",
    callback: handleExport,
  };

  return (
    <Dialog
      open={app !== null}
      title="Export app"
      primaryAction={primaryAction}
      onClose={onClose}
      content={
        <>
          <p className="dialog-message">
            Save <strong>{app?.name}</strong> as a{" "}
            <code>.{PACKAGE_EXTENSION}</code> package.
          </p>

          <div className="export-option">
            <div className="export-option-text">
              <h3>Include app data</h3>
              <p>Bundle the app's database and settings.</p>
            </div>

            <Switch
              checked={includeData}
              disabled={exporting}
              aria-label="Include app data"
              onCheckedChange={handleIncludeDataChange}
            />
          </div>

          <div
            className={
              includeData ? "export-option" : "export-option export-option-muted"
            }
          >
            <div className="export-option-text">
              <h3>Include secrets</h3>
              <p>Keep network secret values instead of redacting them.</p>
            </div>

            <Switch
              checked={includeSecrets}
              disabled={!includeData || exporting}
              aria-label="Include secrets"
              onCheckedChange={setIncludeSecrets}
            />
          </div>

          {error && <ErrorState message={error} />}
        </>
      }
    />
  );
}

export default ExportAppDialog;
