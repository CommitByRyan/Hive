import React from "react";

export type TabItem = {
  id: string;
  label: string;
  content: React.ReactNode;
};

export type TabsProps = Omit<React.ComponentPropsWithoutRef<"div">, "children"> & {
  items: TabItem[];
};

export function Tabs({ items, className, ...props }: TabsProps) {
  const [activeId, setActiveId] = React.useState(items[0]?.id ?? "");
  const tabsRef = React.useRef<Record<string, HTMLButtonElement | null>>({});
  const classes = ["hive-tabs", className ?? ""].filter(Boolean).join(" ");

  const moveFocus = (currentIndex: number, offset: number) => {
    const nextIndex = (currentIndex + offset + items.length) % items.length;
    const nextItem = items[nextIndex];
    if (nextItem) {
      setActiveId(nextItem.id);
      tabsRef.current[nextItem.id]?.focus();
    }
  };

  const onKeyDown = (event: React.KeyboardEvent, index: number) => {
    if (event.key === "ArrowRight") {
      event.preventDefault();
      moveFocus(index, 1);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      moveFocus(index, -1);
    }
  };

  return (
    <div {...props} className={classes}>
      <div className="hive-tab-list" role="tablist" aria-label="设计系统示例标签页">
        {items.map((item, index) => {
          const selected = item.id === activeId;
          return (
            <button
              key={item.id}
              ref={(node) => {
                tabsRef.current[item.id] = node;
              }}
              type="button"
              role="tab"
              id={`hive-tab-${item.id}`}
              aria-selected={selected}
              aria-controls={`hive-tabpanel-${item.id}`}
              tabIndex={selected ? 0 : -1}
              className="hive-tab"
              onClick={() => setActiveId(item.id)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              {item.label}
            </button>
          );
        })}
      </div>
      {items.map((item) => (
        <div
          key={item.id}
          role="tabpanel"
          id={`hive-tabpanel-${item.id}`}
          aria-labelledby={`hive-tab-${item.id}`}
          hidden={item.id !== activeId}
          className="hive-tab-panel"
        >
          {item.id === activeId ? item.content : null}
        </div>
      ))}
    </div>
  );
}
