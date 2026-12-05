import { useState } from "react";

import Button from "../../../../components/Button";
import Dialog, { type DialogAction } from "../../../../components/Dialog";
import { useToast } from "../../../../components/Toast";
import { deleteAppDatabase } from "../../../../services/database";
import type { SettingsSectionProps } from "../../SettingsPage";
import { SettingsItem } from "../../components/SettingsHighlight";
import SettingsPanel from "../../components/SettingsPanel";
import "./DatabaseSection.css";

function DatabaseSection({ appId }: SettingsSectionProps) {
  const { showToast } = useToast();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [deleting, setDeleting] = useState(false);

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
        description="Settings related to the app's local SQLite databse."
      >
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
