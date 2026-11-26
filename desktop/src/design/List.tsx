import React from "react";

export type ListItem = {
  id: string;
  leading?: React.ReactNode;
  label: string;
  trailing?: React.ReactNode;
};

export type ListProps = Omit<React.ComponentPropsWithoutRef<"ul">, "children"> & {
  items: ListItem[];
};

export function List({ items, className, ...props }: ListProps) {
  const classes = ["hive-list", className ?? ""].filter(Boolean).join(" ");
  return (
    <ul {...props} className={classes}>
      {items.map((item) => (
        <li key={item.id} className="hive-list-item">
          {item.leading ? <span>{item.leading}</span> : null}
          <span>{item.label}</span>
          {item.trailing ? <span>{item.trailing}</span> : null}
        </li>
      ))}
    </ul>
  );
}
