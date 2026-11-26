import React from "react";

export type SidebarItem = {
  id: string;
  href: string;
  label: string;
  current?: boolean;
  trailing?: React.ReactNode;
};

export type SidebarProps = Omit<React.ComponentPropsWithoutRef<"nav">, "children"> & {
  title: string;
  items: SidebarItem[];
};

export function Sidebar({ title, items, className, ...props }: SidebarProps) {
  return (
    <nav
      {...props}
      className={["hive-sidebar", className ?? ""].filter(Boolean).join(" ")}
      aria-label={title}
    >
      <h2 className="hive-sidebar-title">{title}</h2>
      <ul className="hive-sidebar-list">
        {items.map((item) => (
          <li key={item.id}>
            <a
              href={item.href}
              className="hive-sidebar-item"
              aria-current={item.current ? "page" : undefined}
            >
              <span>{item.label}</span>
              {item.trailing ? <span>{item.trailing}</span> : null}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
