import type { ButtonHTMLAttributes, MouseEvent } from "react";

import "./Switch.css";

export interface SwitchProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange"> {
  checked: boolean;
  onCheckedChange?: (checked: boolean) => void;
}

function Switch({
  checked,
  onCheckedChange,
  className,
  disabled,
  type = "button",
  onClick,
  ...props
}: SwitchProps) {
  const classes = ["switch", checked && "switch-checked", className]
    .filter(Boolean)
    .join(" ");

  function handleClick(event: MouseEvent<HTMLButtonElement>) {
    onClick?.(event);

    if (!event.defaultPrevented) {
      onCheckedChange?.(!checked);
    }
  }

  return (
    <button
      {...props}
      type={type}
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      className={classes}
      onClick={handleClick}
    >
      <span className="switch-thumb" aria-hidden="true" />
    </button>
  );
}

export default Switch;
