import React from "react";
import type { DesignMode } from "./tokens";
import { modeAccent } from "./tokens";

export type WorkspaceLayoutProps = React.ComponentPropsWithoutRef<"section"> & {
  mode: DesignMode;
  title: string;
  description: string;
  toolbar?: React.ReactNode;
};

export function WorkspaceLayout({
  mode,
  title,
  description,
  toolbar,
  className,
  children,
  ...props
}: WorkspaceLayoutProps) {
  return (
    <section
      {...props}
      className={["hive-workspace", className ?? ""].filter(Boolean).join(" ")}
      style={{ "--hive-mode-accent": modeAccent[mode] } as React.CSSProperties}
    >
      <header className="hive-workspace-header">
        <div className="hive-workspace-heading">
          <h1 className="hive-workspace-title">{title}</h1>
          <p className="hive-workspace-description">{description}</p>
        </div>
        {toolbar ? <div className="hive-workspace-toolbar">{toolbar}</div> : null}
      </header>
      <div className="hive-workspace-body">{children}</div>
    </section>
  );
}
