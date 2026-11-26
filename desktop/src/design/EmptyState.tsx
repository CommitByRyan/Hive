import React from "react";

export type EmptyStateProps = React.ComponentPropsWithoutRef<"div"> & {
  title: string;
  description: string;
  action?: React.ReactNode;
};

export function EmptyState({
  title,
  description,
  action,
  className,
  ...props
}: EmptyStateProps) {
  const classes = ["hive-empty", className ?? ""].filter(Boolean).join(" ");
  return (
    <div {...props} className={classes}>
      <h4 className="hive-empty-title">{title}</h4>
      <p className="hive-empty-description">{description}</p>
      {action ? <div>{action}</div> : null}
    </div>
  );
}
