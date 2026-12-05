import type { ReactNode } from "react";

import "./ErrorState.css";

export type ErrorStateVariant = "card" | "page";

export interface ErrorStateProps {
  /** Short error summary. */
  title?: string;
  /** Error details. */
  message: string;
  /** Optional action, such as a retry or close button. */
  action?: ReactNode;
  /** Layout used to present the error. */
  variant?: ErrorStateVariant;
  className?: string;
}

/** Shows an error message as an alert. */
function ErrorState({
  title,
  message,
  action,
  variant = "card",
  className,
}: ErrorStateProps) {
  const classes = ["error-state", `error-state-${variant}`, className]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={classes} role="alert">
      {title && <h1 className="error-state-title">{title}</h1>}
      <p className="error-state-message">{message}</p>
      {action && <div className="error-state-action">{action}</div>}
    </div>
  );
}

export default ErrorState;
