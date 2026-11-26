import React from "react";

export type BadgeTone = "neutral" | "info" | "success" | "warning" | "danger" | "busy";

export type BadgeProps = React.ComponentPropsWithoutRef<"span"> & {
  tone?: BadgeTone;
};

export function Badge({ tone = "neutral", className, children, ...props }: BadgeProps) {
  const classes = ["hive-badge", `hive-badge-${tone}`, className ?? ""]
    .filter(Boolean)
    .join(" ");
  return (
    <span {...props} className={classes}>
      {children}
    </span>
  );
}
