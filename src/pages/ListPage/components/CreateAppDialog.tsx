import { useEffect, useState } from "react";

import Dialog, { type DialogAction } from "../../../components/Dialog";
import { createApp } from "../../../services/apps";

interface CreateAppDialogProps {
  open: boolean;
  onClose: () => void;
  onCreated: () => void;
}

function CreateAppDialog({ open, onClose, onCreated }: CreateAppDialogProps) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Clear the form once the dialog closes so the next open starts fresh.
  useEffect(() => {
    if (open) {
      return;
    }

    setName("");
    setDescription("");
    setSubmitting(false);
    setError(null);
  }, [open]);

  async function handleCreate() {
    if (submitting) {
      return;
    }

    setSubmitting(true);
    setError(null);

    try {
      await createApp(name, description);
      onCreated();
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSubmitting(false);
    }
  }

  const primaryAction: DialogAction = {
    text: submitting ? "Creating…" : "Create app",
    callback: handleCreate,
  };

  return (
    <Dialog
      open={open}
      title="New app"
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
