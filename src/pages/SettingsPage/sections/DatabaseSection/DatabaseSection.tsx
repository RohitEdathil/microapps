import { useState } from "react";

import Button from "../../../../components/Button";
import Dialog, { type DialogAction } from "../../../../components/Dialog";
import ErrorState from "../../../../components/ErrorState";
import Switch from "../../../../components/Switch";
import { useToast } from "../../../../components/Toast";
import { deleteAppDatabase } from "../../../../services/database";
import { useAppSettings } from "../../../../services/settings";
import type { SettingsSectionProps } from "../../SettingsPage";
import { SettingsItem } from "../../components/SettingsHighlight";
import SettingsPanel from "../../components/SettingsPanel";
import "./DatabaseSection.css";

function DatabaseSection({ appId }: SettingsSectionProps) {
  const { showToast } = useToast();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const {
    settings,
    loading: settingsLoading,
    saving: settingsSaving,
    error: settingsError,
    save: saveSettings,
  } = useAppSettings(appId);

  async function handleAgentAccessChange(enabled: boolean) {
    if (!settings || settingsSaving) {
      return;
    }

    try {
      await saveSettings({
        ...settings,
        database: {
          ...settings.database,
          agent_live_data_access_allowed: enabled,
        },
      });
      showToast(
        enabled
          ? "Agent access to live data enabled."
          : "Agent access to live data disabled.",
      );
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
    }
  }

  async function handleDeleteDatabase() {
    if (deleting) {
      return;
    }

    setDeleting(true);

    try {
      const existed = await deleteAppDatabase(appId);
      setConfirmOpen(false);
      showToast(
        existed ? "Database deleted." : "No database found to delete.",
      );
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
    } finally {
      setDeleting(false);
    }
  }

  const primaryAction: DialogAction = {
    text: deleting ? "Deleting…" : "Delete database",
    callback: handleDeleteDatabase,
  };

  return (
    <>
      <SettingsPanel
        titleId="database-title"
        title="Database"
        description="Settings related to the app's local SQLite database."
      >
        {settingsError ? (
          <ErrorState
            variant="card"
            message="Couldn’t load this app’s settings."
          />
        ) : (
          <>
            <SettingsItem
              itemId="agent-live-data-access"
              className="settings-item"
            >
              <div className="settings-item-text">
                <h3>Agent access to live data</h3>
                <p>
                  Allow the agent to read and modify the app's live database. Off
                  by default.
                </p>
              </div>

              <Switch
                checked={
                  settings?.database.agent_live_data_access_allowed ?? false
                }
                disabled={
                  settingsLoading || settingsSaving || settings === null
                }
                aria-label="Agent access to live data"
                onCheckedChange={(enabled) => {
                  void handleAgentAccessChange(enabled);
                }}
              />
            </SettingsItem>

            <SettingsItem
              itemId="delete-database"
              className="settings-item"
              tabIndex={-1}
            >
              <div className="settings-item-text">
                <h3>Delete database</h3>
                <p>Permanently delete the database and everything in it.</p>
              </div>

              <Button
                variant="danger"
                size="compact"
                onClick={() => setConfirmOpen(true)}
              >
                Delete database
              </Button>
            </SettingsItem>
          </>
        )}
      </SettingsPanel>

      <Dialog
        open={confirmOpen}
        title="Delete database?"
        primaryAction={primaryAction}
        isDestructive
        onClose={() => setConfirmOpen(false)}
        content={
          <p className="dialog-message">
            The database and everything in it will be permanently deleted. This
            can’t be undone.
          </p>
        }
      />
    </>
  );
}

export default DatabaseSection;
