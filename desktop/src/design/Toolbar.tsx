import React from "react";

export type ToolbarProps = React.ComponentProps<"div"> & {
  label: string;
};

export function Toolbar({ label, className, children, ...props }: ToolbarProps) {
  const classes = ["hive-toolbar", className ?? ""].filter(Boolean).join(" ");
  return (
    <div {...props} className={classes} role="toolbar" aria-label={label}>
      {children}
    </div>
  );
}
