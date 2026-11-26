import React from "react";

export type StatusDotProps = React.ComponentPropsWithoutRef<"span"> & {
  color: string;
  label: string;
  large?: boolean;
};

export function StatusDot({ color, label, large = false, className, ...props }: StatusDotProps) {
  const classes = [
    "hive-status-dot",
    large ? "hive-status-dot-lg" : "",
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <span
      {...props}
      className={classes}
      style={{ ...(props.style), "--hive-status-color": color } as React.CSSProperties}
    >
      {label}
    </span>
  );
}
