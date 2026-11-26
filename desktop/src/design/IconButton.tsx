import React from "react";

export type IconButtonProps = React.ComponentProps<"button"> & {
  loading?: boolean;
};

export function IconButton({
  className,
  disabled,
  loading = false,
  children,
  ...props
}: IconButtonProps) {
  const classes = ["hive-icon-button", className ?? ""].filter(Boolean).join(" ");
  return (
    <button
      {...props}
      className={classes}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
    >
      {loading ? <span aria-hidden="true" className="hive-button-spinner" /> : children}
    </button>
  );
}
