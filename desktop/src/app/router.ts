import { useEffect, useState } from "react";

export type Route = "thread" | "plan" | "review" | "settings";

export function parseRoute(hash: string): Route {
  const value = hash.replace(/^#\/?/, "").split(/[?/]/)[0];
  switch (value) {
    case "plan":
      return "plan";
    case "review":
      return "review";
    case "settings":
      return "settings";
    default:
      return "thread";
  }
}

export function routeHref(route: Route): string {
  return `#/${route}`;
}

export function navigate(route: Route): void {
  if (window.location.hash !== routeHref(route)) {
    window.location.hash = routeHref(route);
  }
}

export function useRoute(): Route {
  const [route, setRoute] = useState<Route>(() => parseRoute(window.location.hash));

  useEffect(() => {
    const update = () => setRoute(parseRoute(window.location.hash));
    window.addEventListener("hashchange", update);
    return () => window.removeEventListener("hashchange", update);
  }, []);

  return route;
}
