import React from "react";

export type AppShellProps = React.ComponentPropsWithoutRef<"div"> & {
  header: React.ReactNode;
  sidebar: React.ReactNode;
};

export function AppShell({ header, sidebar, className, children, ...props }: AppShellProps) {
  return (
    <div {...props} className={["hive-app-shell", className ?? ""].filter(Boolean).join(" ")}>
      <header className="hive-app-shell-header">{header}</header>
      <div className="hive-app-shell-body">
        <aside className="hive-app-sidebar">{sidebar}</aside>
        <main className="hive-app-main">{children}</main>
      </div>
    </div>
  );
}
