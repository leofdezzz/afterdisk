import { invoke, isTauri } from "@tauri-apps/api/core";

export interface Location {
  id: number; path: string; label: string; demo: boolean;
  options: { excludes: string[] };
  captures: number; history_bytes: number; last: number | null;
}
export interface Volume { path: string; label: string; fs: string; total: number; free: number }
export interface Settings {
  theme: "system" | "light" | "dark";
  language: "system" | "en" | "es";
  capture_every_hours: number;
  retention: { enabled: boolean; all_days: number; daily_days: number; weekly_days: number };
  watch: number | null;
  notify: boolean;
  alerts: { growth_per_minute: number; removed_in_ten_seconds: number };
}
export interface Overview {
  version: string; locations: Location[]; volumes: Volume[]; home: string | null;
  settings: Settings; database: { path: string; bytes: number };
}
export interface Snapshot {
  id: number; taken_at: number; automatic: boolean; pinned: boolean; note: string;
  alloc: number; size: number; files: number; issue_count: number; stored: number;
}
export interface FilmNode { name: string; parent: number; dir: boolean; sizes: number[]; mtime: number }
export interface Film { path: string; times: number[]; ids: number[]; threshold: number; nodes: FilmNode[] }
export type Kind = "created" | "removed" | "modified" | "moved" | "unknown";
export interface Change {
  kind: Kind; path: string; from?: string; dir: boolean;
  before: number; after: number; files: number; mtime: number;
}
export interface Hotspot { path: string; dir: boolean; before: number; after: number; rule: string | null }
interface Tally { items: number; files: number; bytes: number }
export interface Comparison {
  summary: { before: number; after: number } & Record<"created" | "removed" | "modified" | "moved" | "unknown", Tally>;
  hotspots: Hotspot[]; changes: Change[]; matching: number; total: number;
}
export interface Row {
  name: string; dir: boolean; files: number; mtime: number; size: number;
  before: number | null; after: number | null;
  skipped: boolean; unreadable: boolean; linked: boolean;
  rule: { name: string; category: string; regenerable: boolean; hint: string } | null;
}
interface Item { path: string; name: string; bytes: number; hint: string }
export type Insight =
  | { kind: "forecast"; days: number; soonest: number; latest: number | null; per_day: number; free: number; captures: number }
  | { kind: "growth"; path: string; rule: string | null; delta: number; after: number; days: number }
  | { kind: "accelerating"; path: string; per_day: number; usual_per_day: number; factor: number; delta: number }
  | { kind: "reclaimable"; category: string; bytes: number; items: Item[] }
  | { kind: "dormant"; bytes: number; idle_days: number; items: Item[] }
  | { kind: "unreadable"; count: number };
export interface Job {
  location: number; paused: boolean; cancelled: boolean; finished: boolean;
  progress: { files: number; dirs: number; bytes: number; errors: number; current: string };
  snapshot: Snapshot | null; error: string | null;
}
export interface Writer { pid: number; name: string; started: number }
export interface LiveEvent {
  time: number; kind: "created" | "modified" | "removed" | "renamed"; path: string; from?: string;
  dir: boolean; files: number; folded: boolean; delta: number; writer?: Writer; recovered?: boolean;
}
export interface LiveState {
  root: string; since: number; mode: "events" | "polling"; reason: string | null; watched: number;
  delta: number; created: number; modified: number; removed: number; renamed: number; recoveries: number;
  recent: LiveEvent[];
  folders: { path: string; delta: number; churn: number; changes: number; last: number }[];
  alerts: { time: number; kind: "growth" | "deletions"; path: string; amount: number }[];
}
export interface WatchState { location: number | null; starting: boolean; error: string | null; state: LiveState | null }
export interface TraceSession { id: number; name: string; program: string | null; roots: string[]; started: number; ended: number | null }
export interface TraceStatus {
  stage: "idle" | "starting" | "recording" | "finishing";
  session: TraceSession | null; live: LiveState[]; finished: number | null; error: string | null;
}
type Group = "session" | "background";
export interface TraceChange {
  path: string; kind: Kind; from?: string; dir: boolean; before: number; after: number; files: number;
  group: Group; writer?: Writer; rule?: string;
  reason: "written-by-command" | "writer-started-during" | "writer-running-before" | "active-before" | "observed";
}
export interface SystemChange {
  area: "service" | "enabled-service" | "startup" | "package" | "application" | "scheduled-task" | "environment"
    | "path-entry" | "shell-startup" | "registry-key";
  kind: "added" | "removed" | "changed"; name: string; before?: string; after?: string;
}
interface Totals { created: number; modified: number; removed: number; moved: number; bytes: number }
export interface TraceReport {
  session: TraceSession; totals: Totals; background: Totals; changes: TraceChange[]; total_changes: number;
  system: SystemChange[]; live: boolean; timeline: (LiveEvent & { group: Group })[]; total_events: number;
  transient: LiveEvent[]; total_transient: number; recoveries: number; unread: number;
}
export interface Residue {
  checked: number; gone: number; files: number; bytes: number; system: SystemChange[];
  left: { path: string; dir: boolean; files: number; bytes: number; group: Group }[];
}
export interface Compare { location: number; from: number; to: number; path: string }

interface Calls {
  overview: [Record<string, never>, Overview];
  snapshots: [{ id: number }, Snapshot[]];
  issues: [{ id: number }, { path: string; reason: string }[]];
  add_location: [{ path: string }, Location];
  remove_location: [{ id: number }, null];
  set_excludes: [{ location: number; excludes: string[] }, null];
  install_demo: [Record<string, never>, Location];
  capture: [{ location: number; note?: string }, null];
  job: [Record<string, never>, Job | null];
  pause: [{ paused: boolean }, null];
  cancel: [Record<string, never>, null];
  film: [{ location: number; path: string; detail: number }, Film];
  compare: [Compare & { query: string; kinds: Kind[]; limit: number }, Comparison];
  contents: [Compare & { limit: number }, { rows: Row[]; total: number }];
  insights: [Compare, { insights: Insight[]; rule_problems: string[] }];
  report: [{ location: number; from: number; to: number; format: string; anonymize: boolean; output: string }, null];
  annotate: [{ id: number; note: string; pinned: boolean }, null];
  delete_snapshot: [{ id: number }, null];
  save_settings: [Settings, null];
  watch_state: [Record<string, never>, WatchState];
  trace_status: [Record<string, never>, TraceStatus];
  trace_start: [{ name: string; roots: string[] }, null];
  trace_finish: [Record<string, never>, null];
  trace_cancel: [Record<string, never>, null];
  trace_resume: [{ id: number }, null];
  traces: [Record<string, never>, TraceSession[]];
  trace: [{ id: number }, TraceReport];
  trace_residue: [{ id: number }, Residue];
  trace_delete: [{ id: number }, null];
  trace_report: [{ id: number; format: string; anonymize: boolean; output: string }, null];
}

export const desktop = isTauri();

export async function call<K extends keyof Calls>(name: K, args: Calls[K][0]): Promise<Calls[K][1]> {
  if (desktop) return invoke("rpc", { name, args });
  const r = await fetch(`/rpc/${name}`, {
    method: "POST",
    headers: { "x-afterdisk": "1" },
    body: JSON.stringify(args),
  });
  const body = await r.json();
  if (!r.ok) throw body;
  return body;
}

export async function reveal(base: string, path: string) {
  if (desktop) await invoke("reveal", { base, path });
}

export async function pickFolder(): Promise<string | null> {
  if (!desktop) return prompt("Folder");
  const { open } = await import("@tauri-apps/plugin-dialog");
  return open({ directory: true });
}

export async function pickReportPath(name: string): Promise<string | null> {
  if (!desktop) return prompt("File", `/tmp/${name}`);
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({
    defaultPath: name,
    filters: [
      { name: "HTML", extensions: ["html"] },
      { name: "Markdown", extensions: ["md"] },
      { name: "JSON", extensions: ["json"] },
    ],
  });
}
