import React from "react";

export type AppShellProps = React.ComponentPropsWithoutRef<"div"> & {
  header: React.ReactNode;
  sidebar: React.ReactNode;
  theme?: string;
  shell?: string;
};

export function AppShell({
  header,
  sidebar,
  className,
  children,
  theme = "hive-dark",
  shell = "app-shell",
  ...props
}: AppShellProps) {
  return (
    <div
      {...props}
      data-hive-theme={theme}
      data-hive-shell={shell}
      className={["hive-app-shell", className ?? ""].filter(Boolean).join(" ")}
    >
      <header className="hive-app-shell-header">{header}</header>
      <div className="hive-app-shell-body">
        <aside className="hive-app-sidebar">{sidebar}</aside>
        <main className="hive-app-main">{children}</main>
      </div>
    </div>
  );
}
