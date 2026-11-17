import { useEffect, useState } from "react";

import Dialog, { type DialogAction } from "../../../components/Dialog";
import {
  createApp,
  updateApp,
  type App,
} from "../../../services/apps";

interface CreateAppDialogProps {
  open: boolean;
  /** App to edit. When null, the dialog creates a new app. */
  app: App | null;
  onClose: () => void;
  onSaved: () => void;
}

function CreateAppDialog({ open, app, onClose, onSaved }: CreateAppDialogProps) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isEditing = app !== null;

  // Populate the form from the app being edited, and clear it once the dialog
  // closes so the next open starts fresh.
  useEffect(() => {
    if (open) {
      setName(app?.name ?? "");
      setDescription(app?.description ?? "");
      setSubmitting(false);
      setError(null);
      return;
    }

    setName("");
    setDescription("");
    setSubmitting(false);
    setError(null);
  }, [open, app]);

  async function handleSubmit() {
    if (submitting) {
      return;
    }

    setSubmitting(true);
    setError(null);

    try {
      if (app) {
        await updateApp(app.id, name, description);
      } else {
        await createApp(name, description);
      }

      onSaved();
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSubmitting(false);
    }
  }

  const primaryAction: DialogAction = {
    text: submitting
      ? isEditing
        ? "Saving…"
        : "Creating…"
      : isEditing
        ? "Save changes"
        : "Create app",
    callback: handleSubmit,
  };

  return (
    <Dialog
      open={open}
      title={isEditing ? "Edit app" : "New app"}
      primaryAction={primaryAction}
      onClose={onClose}
      content={
        <>
          <label className="dialog-field">
            Name
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="My app"
              required
              maxLength={80}
            />
          </label>

          <label className="dialog-field">
            Description
            <textarea
              value={description}
              onChange={(event) => setDescription(event.target.value)}
              placeholder="What does this app do?"
              rows={3}
              maxLength={280}
            />
          </label>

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

export default CreateAppDialog;
