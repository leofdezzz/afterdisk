import { useEffect, useRef, useState } from "react";
import { call, desktop, reveal, type Compare, type Comparison, type Insight, type Kind, type Location, type Row, type Settings, type Snapshot } from "./api.ts";
import { bytes, date, fileCount, num, signed, span, t, type Key } from "./i18n.ts";
import { Live } from "./Live.tsx";

export type Tab = "story" | "changes" | "contents" | "live";
export const TABS: Tab[] = ["story", "changes", "contents", "live"];

interface Props {
  tab: Tab;
  onTab(t: Tab): void;
  location: Location;
  a: Snapshot;
  b: Snapshot;
  only: boolean;
  path: string;
  /** Live sizes while the timeline moves. */
  now: number;
  before: number;
 
  selected: string | null;
  onSelect(p: string): void;
  onZoom(p: string): void;
  onError(e: unknown): void;
  settings: Settings;
  onSettings(patch: Partial<Settings>): Promise<void>;
}

const tone = (d: number) => (d > 0 ? "add" : d < 0 ? "free" : "same");
const split = (p: string): [string, string] => {
  const i = p.lastIndexOf("/");
  return i < 0 ? ["", p] : [p.slice(0, i + 1), p.slice(i + 1)];
};

/** Keeps the previous result on screen while the next one loads. */
function useLoaded<T>(load: () => Promise<T>, deps: unknown[], onError: (e: unknown) => void): T | null {
  const [value, set] = useState<T | null>(null);
  useEffect(() => {
    let live = true;
    load().then((v) => live && set(v), (e) => live && onError(e));
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return value;
}

export function Rail(p: Props) {
  const delta = p.now - p.before;
  return (
    <aside className="rail">
      <header className="net">
        <div className={`figure ${tone(delta)}`}>{delta === 0 && !p.only ? t("noChange") : p.only ? bytes(p.now) : signed(delta)}</div>
        <div className="dim">
          {p.only
            ? date(p.b.taken_at, true)
            : `${t("sinceDate", { date: date(p.a.taken_at) })} · ${t("fromTo", { a: bytes(p.before), b: bytes(p.now) })}`}
        </div>
      </header>
      <div className="tabs" role="tablist">
        {TABS.map((id) => (
          <button key={id} role="tab" id={`tab-${id}`} aria-selected={p.tab === id} aria-controls="panel" onClick={() => p.onTab(id)}>{t(id)}</button>
        ))}
      </div>
      <div className="panel" id="panel" role="tabpanel" aria-labelledby={`tab-${p.tab}`}>
        {p.tab === "story" ? <Story {...p} /> : p.tab === "changes" ? <Changes {...p} /> : p.tab === "contents" ? <Contents {...p} />
          : <Live location={p.location} settings={p.settings} onSettings={p.onSettings} onSelect={p.onSelect} onError={p.onError} />}
      </div>
    </aside>
  );
}

const compareOf = (p: Props): Compare => ({ location: p.location.id, from: p.a.id, to: p.b.id, path: p.path });
const keyOf = (p: Props) => [p.location.id, p.a.id, p.b.id, p.path];

function Story(p: Props) {
  const c = useLoaded<Comparison>(() => call("compare", { ...compareOf(p), query: "", kinds: [], limit: 1 }), keyOf(p), p.onError);
  const n = useLoaded(() => call("insights", compareOf(p)), [p.location.id, p.a.id, p.b.id], p.onError);
  const hot = c?.hotspots.slice(0, 7) ?? [];
  const max = Math.max(1, ...hot.map((h) => Math.abs(h.after - h.before)));
  const covered = new Set(hot.map((h) => h.path));
  // The list above already says how much these moved.
  const notes = n?.insights.filter((i) => !(i.kind === "growth" && (covered.has(i.path) || p.path === ""))) ?? [];
  return (
    <>
      {p.only && <section className="start"><h2>{t("startPoint")}</h2><p>{t("startPointHow")}</p></section>}
      {!p.only && p.a.id === p.b.id && <p className="empty">{t("sameMoment")}</p>}
      {hot.length > 0 && (
        <section>
          <h2>{t("where")}</h2>
          <ul className="causes">
            {hot.map((h) => {
              const d = h.after - h.before;
              const [dir, name] = split(h.path);
              return (
                <li key={h.path}>
                  <button className={p.selected === h.path ? "on" : ""} onClick={() => p.onSelect(h.path)} onDoubleClick={() => h.dir && p.onZoom(h.path)}>
                    <span className="who"><b>{h.rule ?? name}</b><b className={`qty ${tone(d)}`}>{signed(d)}</b></span>
                    <span className="path">{h.rule ? h.path : dir}</span>
                    <span className={`bar ${tone(d)}`} style={{ width: `${(Math.abs(d) / max) * 100}%` }} />
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {n && (
        <section>
          {notes.length > 0 ? <h2>{t("notes")}</h2> : hot.length === 0 && !p.only && p.a.id !== p.b.id && <p className="empty">{t("quiet")}</p>}
          {notes.map((i, k) => <Note key={k} i={i} onSelect={p.onSelect} />)}
          {n.rule_problems.map((r) => <p key={r} className="empty">{r}</p>)}
        </section>
      )}
    </>
  );
}

function Note({ i, onSelect }: { i: Insight; onSelect(p: string): void }) {
  const place = (path: string) => <button className="link path" onClick={() => onSelect(path)}>{path}</button>;
  const items = (list: { path: string; name: string; bytes: number; hint: string }[]) => (
    <details>
      <summary>{list.slice(0, 3).map((x) => x.name).filter((x, k, a) => a.indexOf(x) === k).join(", ")}</summary>
      <ul>
        {list.slice(0, 12).map((x) => (
          <li key={x.path}>
            <span className="who">{place(x.path)}<span className="qty">{bytes(x.bytes)}</span></span>
            {x.hint && <span className="hint">{x.hint}</span>}
          </li>
        ))}
      </ul>
    </details>
  );
  const day = (n: number) => t("days", { n: num(n) });
  switch (i.kind) {
    case "forecast":
      return (
        <article>
          <h3>{t("i_forecast", { days: num(i.days) })}</h3>
          <p>{t("i_forecastWhy", {
            free: bytes(i.free), rate: bytes(i.per_day), n: i.captures, soon: day(i.soonest),
            late: i.latest !== null && i.latest <= 365 ? day(i.latest) : t("i_beyond"),
          })}</p>
        </article>
      );
    case "growth":
      return (
        <article>
          <h3>{t(i.delta > 0 ? "i_grew" : "i_shrank", { who: i.rule ?? split(i.path)[1], delta: bytes(i.delta) })}</h3>
          <p>{t("i_nowAt", { size: bytes(i.after), days: span(i.days * 86400) })} {place(i.path)}</p>
        </article>
      );
    case "accelerating":
      return (
        <article>
          <h3>{t("i_fast", { who: split(i.path)[1] })}</h3>
          <p>{t("i_fastWhy", { now: bytes(i.per_day), usual: bytes(i.usual_per_day) })} {place(i.path)}</p>
        </article>
      );
    case "reclaimable": {
      const known = ["cache", "build", "dependencies", "packages", "temporary", "trash", "logs", "models"];
      const what = t(`c_${known.includes(i.category) ? i.category : "other"}` as Key);
      return <article><h3>{t("i_reclaim", { size: bytes(i.bytes), what })}</h3>{items(i.items)}</article>;
    }
    case "dormant":
      return <article><h3>{t("i_dormant", { size: bytes(i.bytes), days: i.idle_days })}</h3>{items(i.items)}</article>;
    case "unreadable":
      return <article><h3>{t("i_unreadable", { n: num(i.count) })}</h3></article>;
  }
}

const KINDS: Kind[] = ["created", "removed", "modified", "moved", "unknown"];

function Changes(p: Props) {
  const [query, setQuery] = useState("");
  const [asked, setAsked] = useState("");
  const [kinds, setKinds] = useState<Kind[]>([]);
  const [limit, setLimit] = useState(200);
  useEffect(() => {
    const id = setTimeout(() => setAsked(query), 160);
    return () => clearTimeout(id);
  }, [query]);
  const c = useLoaded(
    () => call("compare", { ...compareOf(p), query: asked, kinds, limit }),
    [...keyOf(p), asked, kinds.join(), limit], p.onError,
  );
  const skip = p.path ? p.path.length + 1 : 0;
  return (
    <>
      <div className="filters">
        <input id="filter" type="search" value={query} placeholder={t("filter")} aria-label={t("filter")} onChange={(e) => setQuery(e.target.value)} />
        <div className="chips">
          {KINDS.filter((k) => c && (c.summary[k].items > 0 || kinds.includes(k))).map((k) => (
            <button key={k} aria-pressed={kinds.includes(k)} onClick={() => setKinds(kinds.includes(k) ? kinds.filter((x) => x !== k) : [...kinds, k])}>
              {t(k)} <span className="dim">{num(c!.summary[k].items)}</span>
            </button>
          ))}
        </div>
      </div>
      {c && c.changes.length === 0 && <p className="empty">{c.total === 0 ? t("nothingChanged") : t("noMatches")}</p>}
      <ul className="rows">
        {c?.changes.map((x) => {
          const d = x.kind === "unknown" ? 0 : x.after - x.before;
          const [dir, name] = split(x.path.slice(skip));
          return (
            <li key={x.kind + x.path}>
              <button className={p.selected === x.path ? "on" : ""} title={x.path} onClick={() => p.onSelect(x.path)}
                onDoubleClick={() => x.dir && p.onZoom(x.path)}>
                <span className="who">
                  <span className="name">{name}{x.dir ? "/" : ""}</span>
                  <span className={`qty ${tone(d)}`}>{signed(d)}</span>
                </span>
                <span className="path">{t(x.kind)}{x.from ? ` · ${t("movedFrom", { path: x.from })}` : dir ? ` · ${dir}` : ""}</span>
              </button>
            </li>
          );
        })}
      </ul>
      {c && c.matching > c.changes.length && (
        <button className="link more" onClick={() => setLimit(limit + 400)}>{t("showing", { n: num(c.changes.length), total: num(c.matching) })} …</button>
      )}
    </>
  );
}

function Contents(p: Props) {
  const c = useLoaded(() => call("contents", { ...compareOf(p), limit: 500 }), keyOf(p), p.onError);
  const list = useRef<HTMLUListElement>(null);
  const max = Math.max(1, ...(c?.rows.map((r) => Math.max(r.after ?? 0, r.before ?? 0)) ?? []));
  const full = (r: Row) => (p.path ? `${p.path}/${r.name}` : r.name);
  const chosen = c?.rows.find((r) => full(r) === p.selected);
  return (
    <>
      <ul className="rows contents" ref={list} onKeyDown={(e) => {
        const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
        if (!step) return;
        const all = [...list.current!.querySelectorAll("button")];
        const i = all.indexOf(document.activeElement as HTMLButtonElement);
        all[i + step]?.focus();
        e.preventDefault();
      }}>
        {c?.rows.map((r) => {
          const d = (r.after ?? 0) - (r.before ?? 0);
          const what = r.after === null ? t("gone") : r.before === null && !p.only ? t("isNew") : null;
          const state = r.unreadable ? t("unreadable") : r.skipped ? t("skipped") : r.linked ? t("linked") : what;
          return (
            <li key={r.name}>
              <button className={p.selected === full(r) ? "on" : ""} onClick={() => p.onSelect(full(r))}
                onDoubleClick={() => r.dir && p.onZoom(full(r))}
                onKeyDown={(e) => { if (e.key === "Enter" && r.dir && p.selected === full(r)) { e.preventDefault(); p.onZoom(full(r)); } }}>
                <span className="who">
                  <span className={r.after === null ? "name gone" : "name"}>{r.name}{r.dir ? "/" : ""}</span>
                  <span className="qty">{r.after === null ? "—" : bytes(r.after)}</span>
                </span>
                <span className="who path">
                  <span>{[r.rule?.name, state].filter(Boolean).join(" · ") || (r.dir ? fileCount(r.files) : date(r.mtime))}</span>
                  {d !== 0 && !p.only && <span className={`qty ${tone(d)}`}>{signed(d)}</span>}
                </span>
                <span className="bar" style={{ width: `${((r.after ?? 0) / max) * 100}%` }} />
              </button>
            </li>
          );
        })}
      </ul>
      {c && c.rows.length === 0 && <p className="empty">{t("nothingChanged")}</p>}
      {c && c.total > c.rows.length && <p className="empty">{t("showing", { n: num(c.rows.length), total: num(c.total) })}</p>}
      {chosen?.rule && (chosen.rule.regenerable || chosen.rule.hint) && (
        <p className="hintbox">{chosen.rule.regenerable && <b>{t("regenerable")}. </b>}{chosen.rule.hint}</p>
      )}
    </>
  );
}

export function SelectionBar({ location, path, dir, onZoom }: { location: Location; path: string; dir: boolean; onZoom(p: string): void }) {
  return (
    <div className="selection">
      <span className="path" title={path}>{path}</span>
      {dir && <button className="quiet" onClick={() => onZoom(path)}>{t("zoom")}</button>}
      {desktop && !location.demo && <button className="quiet" onClick={() => void reveal(location.path, path)}>{t("reveal")}</button>}
    </div>
  );
}
