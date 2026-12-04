import { lazy, Suspense } from "react";
import { NavLink, Navigate, Route, Routes } from "react-router";
import { Button, cx } from "./components/ui";
import { shortId } from "./lib/format";
import { useClient, useSession } from "./lib/session";
import { useTheme } from "./lib/theme";
import { Dashboard } from "./screens/Dashboard";
import { SignIn } from "./screens/SignIn";

// Route-based code splitting: sign-in and the dashboard load with the app; each other
// screen (the graph pulls in React Flow) is fetched from this origin on first visit.
const Agents = lazy(() => import("./screens/Agents").then((m) => ({ default: m.Agents })));
const Audit = lazy(() => import("./screens/Audit").then((m) => ({ default: m.Audit })));
const EventMonitor = lazy(() => import("./screens/EventMonitor").then((m) => ({ default: m.EventMonitor })));
const Conflicts = lazy(() => import("./screens/Conflicts").then((m) => ({ default: m.Conflicts })));
const Consolidation = lazy(() => import("./screens/Consolidation").then((m) => ({ default: m.Consolidation })));
const ContextPlayground = lazy(() => import("./screens/ContextPlayground").then((m) => ({ default: m.ContextPlayground })));
const Graph = lazy(() => import("./screens/Graph").then((m) => ({ default: m.Graph })));
const Lifecycle = lazy(() => import("./screens/Lifecycle").then((m) => ({ default: m.Lifecycle })));
const Import = lazy(() => import("./screens/Import").then((m) => ({ default: m.Import })));
const Memories = lazy(() => import("./screens/Memories").then((m) => ({ default: m.Memories })));
const Snapshots = lazy(() => import("./screens/Snapshots").then((m) => ({ default: m.Snapshots })));
const BranchScreen = lazy(() => import("./screens/Branch").then((m) => ({ default: m.BranchScreen })));
const SqlPlayground = lazy(() => import("./screens/SqlPlayground").then((m) => ({ default: m.SqlPlayground })));
const Temporal = lazy(() => import("./screens/Temporal").then((m) => ({ default: m.Temporal })));

const NAV = [
  { to: "/", label: "Dashboard", end: true },
  { to: "/memories", label: "Memory Explorer" },
  { to: "/import", label: "Batch Import" },
  { to: "/temporal", label: "Temporal Intelligence" },
  { to: "/conflicts", label: "Conflict Resolution" },
  { to: "/consolidation", label: "Consolidation" },
  { to: "/lifecycle", label: "Lifecycle" },
  { to: "/snapshots", label: "Snapshots & Branches" },
  { to: "/context", label: "Context Playground" },
  { to: "/graph", label: "Memory Graph" },
  { to: "/sql", label: "SQL Playground" },
  { to: "/agents", label: "Agents" },
  { to: "/events", label: "Event Monitor" },
  { to: "/audit", label: "Security & Audit" },
];

export function App() {
  const { session } = useSession();
  if (!session) return <SignIn />;
  return <Shell />;
}

function ThemeToggle() {
  const [theme, setTheme] = useTheme();
  const next = theme === "dark" ? "light" : "dark";
  return (
    <Button variant="ghost" onClick={() => setTheme(next)} aria-label={`Switch to ${next} theme`}>
      {theme === "dark" ? "Light theme" : "Dark theme"}
    </Button>
  );
}

function Shell() {
  const { agent } = useClient();
  const { lock } = useSession();
  return (
    <div className="flex min-h-screen flex-col md:flex-row">
      <a href="#main" className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded focus:bg-white focus:p-2 dark:focus:bg-zinc-900">
        Skip to content
      </a>
      <aside className="border-b border-zinc-200 bg-white md:sticky md:top-0 md:h-screen md:w-60 md:shrink-0 md:border-r md:border-b-0 dark:border-zinc-800 dark:bg-zinc-900">
        <div className="flex items-center gap-2 px-4 py-4">
          <img src="/favicon.svg" alt="" className="h-7 w-7" />
          <div>
            <div className="text-sm font-semibold">Persistora Studio</div>
            <div className="text-xs text-zinc-600 dark:text-zinc-400">alpha · real API</div>
          </div>
        </div>
        <nav aria-label="Main" className="flex gap-1 overflow-x-auto px-2 pb-3 md:flex-col md:overflow-visible">
          {NAV.map((n) => (
            <NavLink
              key={n.to}
              to={n.to}
              end={n.end ?? false}
              className={({ isActive }) =>
                cx(
                  "rounded-md px-3 py-2 text-sm whitespace-nowrap",
                  isActive
                    ? "bg-indigo-50 font-medium text-indigo-800 dark:bg-indigo-950 dark:text-indigo-100"
                    : "text-zinc-700 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800",
                )
              }
            >
              {n.label}
            </NavLink>
          ))}
        </nav>
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex flex-wrap items-center justify-end gap-3 border-b border-zinc-200 bg-white px-4 py-2 dark:border-zinc-800 dark:bg-zinc-900">
          <span className="text-sm text-zinc-700 dark:text-zinc-300" data-testid="whoami">
            Signed in as <strong>{agent.name}</strong> ({agent.role}) · tenant <span className="font-mono text-xs">{shortId(agent.tenant_id)}</span>
          </span>
          <ThemeToggle />
          <Button onClick={() => lock("signed_out")}>Lock</Button>
        </header>
        <main id="main" className="mx-auto w-full max-w-7xl flex-1 p-4 md:p-6">
          <Suspense fallback={<p role="status" className="text-sm text-zinc-600 dark:text-zinc-400">Loading…</p>}>
            <Routes>
              <Route path="/" element={<Dashboard />} />
              <Route path="/memories" element={<Memories />} />
              <Route path="/memories/:id" element={<Memories />} />
              <Route path="/temporal" element={<Temporal />} />
              <Route path="/temporal/:id" element={<Temporal />} />
              <Route path="/import" element={<Import />} />
              <Route path="/conflicts" element={<Conflicts />} />
              <Route path="/consolidation" element={<Consolidation />} />
              <Route path="/lifecycle" element={<Lifecycle />} />
              <Route path="/snapshots" element={<Snapshots />} />
              <Route path="/branches/:id" element={<BranchScreen />} />
              <Route path="/context" element={<ContextPlayground />} />
              <Route path="/graph" element={<Graph />} />
              <Route path="/graph/:id" element={<Graph />} />
              <Route path="/sql" element={<SqlPlayground />} />
              <Route path="/agents" element={<Agents />} />
              <Route path="/events" element={<EventMonitor />} />
              <Route path="/audit" element={<Audit />} />
              <Route path="*" element={<Navigate to="/" replace />} />
            </Routes>
          </Suspense>
        </main>
      </div>
    </div>
  );
}
