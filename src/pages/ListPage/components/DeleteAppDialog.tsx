import { useEffect, useState } from "react";

import Dialog, { type DialogAction } from "../../../components/Dialog";
import { deleteApp, type App } from "../../../services/apps";

interface DeleteAppDialogProps {
  app: App | null;
  onClose: () => void;
  onDeleted: () => void;
}

function DeleteAppDialog({ app, onClose, onDeleted }: DeleteAppDialogProps) {
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Clear the request state once the dialog closes so the next open starts
  // fresh.
  useEffect(() => {
    if (app) {
      return;
    }

    setDeleting(false);
    setError(null);
  }, [app]);

  async function handleDelete() {
    if (!app || deleting) {
      return;
    }

    setDeleting(true);
    setError(null);

    try {
      await deleteApp(app.id);
      onDeleted();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setDeleting(false);
    }
  }

  const primaryAction: DialogAction = {
    text: deleting ? "Deleting…" : "Delete app",
    callback: handleDelete,
  };

  return (
    <Dialog
      open={app !== null}
      title="Delete app?"
      primaryAction={primaryAction}
      isDestructive
      onClose={onClose}
      content={
        <>
          <p className="dialog-message">
            <strong>{app?.name}</strong> and all of its files will be
            permanently deleted. This can’t be undone.
          </p>

          {error && (
            <p className="dialog-error" role="alert">
              {error}
            </p>
          )}
        </>
      }
    />
  );
}

export default DeleteAppDialog;
