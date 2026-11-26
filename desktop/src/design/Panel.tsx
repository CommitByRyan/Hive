import React from "react";

export type PanelProps = React.ComponentProps<"section"> & {
  title: string;
  description?: string;
  actions?: React.ReactNode;
};

export function Panel({
  title,
  description,
  actions,
  className,
  children,
  ...props
}: PanelProps) {
  const classes = ["hive-panel", className ?? ""].filter(Boolean).join(" ");
  return (
    <section {...props} className={classes}>
      <header className="hive-panel-header">
        <div>
          <h3 className="hive-panel-title">{title}</h3>
          {description ? <p className="hive-panel-description">{description}</p> : null}
        </div>
        {actions ? <div>{actions}</div> : null}
      </header>
      <div className="hive-panel-body">{children}</div>
    </section>
  );
}
