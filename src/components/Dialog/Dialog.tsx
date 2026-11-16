import {
  useEffect,
  useId,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
  type SubmitEvent,
} from "react";

import Button from "../Button";
import "./Dialog.css";

/**
 * A primary or secondary dialog action.
 *
 * `callback` may be async. The dialog disables both actions while it runs and
 * waits for it to settle before re-enabling them.
 */
export interface DialogAction {
  text: string;
  callback: () => void | Promise<void>;
}

/**
 * Modal dialog built on the native `<dialog>` element.
 *
 * `content` is rendered inside a form, so Enter submits `primaryAction` and
 * native validation such as `required` applies. The secondary action defaults
 * to Cancel, which calls `onClose`.
 */
export interface DialogProps {
  open: boolean;
  title: string;
  content: ReactNode;
  primaryAction: DialogAction;
  onClose: () => void;
  isDestructive?: boolean;
  secondaryAction?: DialogAction;
}

function Dialog({
  open,
  title,
  content,
  primaryAction,
  onClose,
  isDestructive = false,
  secondaryAction,
}: DialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const busyRef = useRef(false);
  const titleId = useId();
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const dialog = dialogRef.current;

    if (!dialog) {
      return;
    }

    if (open && !dialog.open) {
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  useEffect(() => {
    if (!open) {
      setBusy(false);
    }
  }, [open]);

  async function runAction(action: DialogAction) {
    if (busyRef.current) {
      return;
    }

    busyRef.current = true;
    setBusy(true);

    try {
      await action.callback();
    } catch (error) {
      console.error(error);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  function handleSubmit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    void runAction(primaryAction);
  }

  function handleSecondary() {
    if (!secondaryAction) {
      onClose();
      return;
    }

    void runAction(secondaryAction);
  }

  function handleBackdropClick(event: MouseEvent<HTMLDialogElement>) {
    if (event.target === event.currentTarget && !busyRef.current) {
      onClose();
    }
  }

  return (
    <dialog
      ref={dialogRef}
      className="dialog"
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={handleBackdropClick}
      onCancel={(event) => {
        if (busyRef.current) {
          event.preventDefault();
        }
      }}
    >
      <form className="dialog-form" onSubmit={handleSubmit}>
        <h2 className="dialog-title" id={titleId}>
          {title}
        </h2>

        <div className="dialog-content">{content}</div>

        <div className="dialog-actions">
          <Button onClick={handleSecondary} disabled={busy}>
            {secondaryAction?.text ?? "Cancel"}
          </Button>
          <Button
            type="submit"
            variant={isDestructive ? "danger" : "primary"}
            disabled={busy}
          >
            {primaryAction.text}
          </Button>
        </div>
      </form>
    </dialog>
  );
}

export default Dialog;
