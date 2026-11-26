import React from "react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

export type ButtonProps = React.ComponentProps<"button"> & {
  variant?: ButtonVariant;
  selected?: boolean;
  loading?: boolean;
};

export function Button({
  variant = "secondary",
  selected = false,
  loading = false,
  className,
  disabled,
  children,
  ...props
}: ButtonProps) {
  const classes = [
    "hive-button",
    `hive-button-${variant}`,
    selected ? "hive-button-selected" : "",
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <button
      {...props}
      className={classes}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
    >
      {loading ? <span aria-hidden="true" className="hive-button-spinner" /> : null}
      {children}
    </button>
  );
}
