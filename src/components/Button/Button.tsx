import type { ButtonHTMLAttributes, Ref } from "react";

import "./Button.css";

export type ButtonVariant = "primary" | "secondary" | "danger";
export type ButtonSize = "default" | "compact";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  ref?: Ref<HTMLButtonElement>;
}

function Button({
  variant = "secondary",
  size = "default",
  type = "button",
  className,
  ref,
  ...props
}: ButtonProps) {
  const classes = [
    "button",
    `button-${variant}`,
    size === "compact" && "button-compact",
    className,
  ]
    .filter(Boolean)
    .join(" ");

  return <button ref={ref} {...props} type={type} className={classes} />;
}

export default Button;
