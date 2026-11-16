import type { ButtonHTMLAttributes, Ref } from "react";

import "./Button.css";

export type ButtonVariant = "primary" | "secondary" | "danger";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  ref?: Ref<HTMLButtonElement>;
}

function Button({
  variant = "secondary",
  type = "button",
  className,
  ref,
  ...props
}: ButtonProps) {
  const classes = ["button", `button-${variant}`, className]
    .filter(Boolean)
    .join(" ");

  return <button ref={ref} {...props} type={type} className={classes} />;
}

export default Button;
