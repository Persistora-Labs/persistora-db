// Light/dark theme. The initial theme follows the operating system; the toggle is kept
// in memory only (Studio writes nothing to browser storage).
import { useSyncExternalStore } from "react";

type Theme = "light" | "dark";
let current: Theme = "light";
const listeners = new Set<() => void>();

function apply(t: Theme) {
  current = t;
  document.documentElement.classList.toggle("dark", t === "dark");
  for (const l of listeners) l();
}

export function initTheme() {
  const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
  apply(mq?.matches ? "dark" : "light");
}

export function setTheme(t: Theme) {
  apply(t);
}

export function useTheme(): [Theme, (t: Theme) => void] {
  const t = useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    () => current,
  );
  return [t, setTheme];
}
