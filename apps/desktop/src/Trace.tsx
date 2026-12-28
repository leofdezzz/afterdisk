import { useCallback, useEffect, useRef, useState } from "react";
import {
  call, desktop, pickReportPath, reveal, type Overview, type Residue, type SystemChange, type TraceChange,
  type TraceReport, type TraceSession, type TraceStatus,
} from "./api.ts";
import { Careful } from "./Dialogs.tsx";
import { EventRow, writerText } from "./Live.tsx";
import { bytes, clock, date, elapsed, fileCount, num, signed, t, type Key } from "./i18n.ts";

const ROWS = 200;
const tone = (d: number) => (d > 0 ? "add" : d < 0 ? "free" : "same");
const title = (s: TraceSession) => s.name || t("untitled");

export function Trace({ overview, onClose, onError }: { overview: Overview; onClose(): void; onError(e: unknown): void }) {
  const [status, setStatus] = useState<TraceStatus | null>(null);
  const [sessions, setSessions] = useState<TraceSession[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const list = useCallback(() => call("traces", {}).then(setSessions), []);
  /** Something is under way whose outcome has not been shown. It may end before the first look. */
  const awaiting = useRef(false);
  const look = useCallback(async () => {
    const s = await call("trace_status", {});
    setStatus(s);
    if (s.stage !== "idle") { awaiting.current = true; return; }
    await list();
    if (!awaiting.current) return;
    awaiting.current = false;
    if (s.error) onError(s.error);
    if (s.finished) setOpen(s.finished);
  }, [list, onError]);
  const stage = status?.stage ?? "idle";
  useEffect(() => { look().catch(onError); }, [look, onError]);
  useEffect(() => {
    if (stage === "idle") return;
    const h = setTimeout(() => look().catch(onError), stage === "recording" ? 700 : 200);
    return () => clearTimeout(h);
  }, [status, stage, look, onError]);

  const act = (work: Promise<unknown>) => { work.then(look).catch(onError); };
  const run = (work: Promise<unknown>) => { awaiting.current = true; act(work); };
  const current = sessions.find((s) => s.id === open);
  return (
    <main className="trace">
      <aside className="sessions">
        <button className="link" onClick={onClose}>← {t("backToMap")}</button>
        <button aria-current={!current} disabled={stage !== "idle" && !current} onClick={() => setOpen(null)}>
          {t(stage === "recording" ? "recordingNow" : "newSession")}
        </button>
        {sessions.length > 0 && <h2>{t("sessions")}</h2>}
        {sessions.map((s) => (
          <button key={s.id} aria-current={s.id === open} onClick={() => setOpen(s.id)}>
            <b>{title(s)}</b><span className="dim">{date(s.started, true)}</span>
          </button>
        ))}
      </aside>
      <div className="sheet">
        {current
          ? current.ended === null
            ? <Unfinished s={current} busy={stage !== "idle"} onFinish={() => { setOpen(null); run(call("trace_resume", { id: current.id })); }}
                onDelete={() => act(call("trace_delete", { id: current.id }))} />
            : <Report key={current.id} id={current.id} onError={onError} onDeleted={() => { setOpen(null); void list().catch(onError); }} />
          : stage === "recording" && status ? <Recording status={status} onFinish={() => run(call("trace_finish", {}))} onCancel={() => act(call("trace_cancel", {}))} />
          : stage !== "idle" ? (
              <div className="wait" role="status">
                <p>{t(stage === "starting" ? "traceStarting" : "traceFinishing")}</p>
                {stage === "starting" && <button onClick={() => act(call("trace_cancel", {}))}>{t("cancel")}</button>}
              </div>
            )
          : <Start overview={overview} onStart={(name, root) => run(call("trace_start", { name, roots: root ? [root] : [] }))} />}
      </div>
    </main>
  );
}

function Start({ overview, onStart }: { overview: Overview; onStart(name: string, root: string): void }) {
  const [name, setName] = useState("");
  const [root, setRoot] = useState("");
  return (
    <form className="intro" onSubmit={(e) => { e.preventDefault(); onStart(name, root); }}>
      <h1>{t("traceTitle")}</h1>
      <p>{t("traceHow")}</p>
      <div className="field">
        <label htmlFor="trace-name">{t("traceName")}</label>
        <input id="trace-name" value={name} maxLength={80} autoFocus onChange={(e) => setName(e.target.value)} />
      </div>
      <div className="field">
        <label htmlFor="trace-root">{t("traceWhere")}</label>
        <select id="trace-root" value={root} onChange={(e) => setRoot(e.target.value)}>
          <option value="">{t("traceSystem")}</option>
          {overview.locations.filter((l) => !l.demo).map((l) => <option key={l.id} value={l.path}>{l.path}</option>)}
        </select>
      </div>
      <button className="primary">{t("traceStart")}</button>
      <p className="dim">{t("tracePrivacy")}</p>
    </form>
  );
}

function Recording({ status, onFinish, onCancel }: { status: TraceStatus; onFinish(): void; onCancel(): void }) {
  const s = status.session!;
  const sum = (f: "created" | "modified" | "removed" | "delta") => status.live.reduce((n, l) => n + l[f], 0);
  const polling = status.live.find((l) => l.mode === "polling");
  const recent = status.live.flatMap((l) => l.recent.map((e) => ({ ...e, path: `${l.root.replace(/\/$/, "")}/${e.path}` })))
    .sort((a, b) => b.time - a.time).slice(0, 40);
  return (
    <>
      <header className="head">
        <div>
          <h1>{title(s)}</h1>
          <p>{t("traceGo")}</p>
        </div>
        <button className="primary" onClick={onFinish}>{t("traceFinish")}</button>
      </header>
      <div className="figure" role="timer">{elapsed(Date.now() / 1000 - s.started)}</div>
      <p className="dim">{t("counts", { c: num(sum("created")), m: num(sum("modified")), r: num(sum("removed")) })} · {signed(sum("delta"))}</p>
      {polling && <p className="dim">{t("polling", { why: polling.reason ?? "" })}</p>}
      <section>
        <h2>{t("lately")}</h2>
        <p className="dim">{t("traceAll")}</p>
        <ul className="events">{recent.map((e, i) => <EventRow key={i} e={e} />)}</ul>
      </section>
      <Careful label={t("traceDiscard")} question={t("traceDiscardSure")} onConfirm={onCancel} />
    </>
  );
}

function Unfinished({ s, busy, onFinish, onDelete }: { s: TraceSession; busy: boolean; onFinish(): void; onDelete(): void }) {
  return (
    <div className="intro">
      <h1>{title(s)}</h1>
      <p>{t("unfinished", { date: date(s.started, true) })}</p>
      <button className="primary" disabled={busy} onClick={onFinish}>{t("traceFinishNow")}</button>
      <Careful label={t("deleteSession")} question={t("deleteSessionSure")} onConfirm={onDelete} />
    </div>
  );
}

function reason(c: TraceChange): string {
  const why = t(`r_${c.reason}` as Key);
  return c.writer ? `${why}: ${writerText(c.writer)}` : why;
}

function Files({ rows, total }: { rows: TraceChange[]; total: number }) {
  return (
    <>
      <ul className="table">
        {rows.slice(0, ROWS).map((c) => (
          <li key={c.path + c.kind}>
            <span className="dim">{t(c.kind)}</span>
            <span>
              <span className="full">{c.path}{c.dir && "/"}</span>
              <span className="dim small">{[c.rule, c.dir && fileCount(c.files), c.from && t("movedFrom", { path: c.from }), c.reason !== "observed" && reason(c)].filter(Boolean).join(" · ")}</span>
            </span>
            <b className={`qty ${tone(c.after - c.before)}`}>{signed(c.after - c.before)}</b>
            {desktop && c.kind !== "removed" && <button className="quiet" onClick={() => void reveal("/", c.path)}>{t("reveal")}</button>}
          </li>
        ))}
      </ul>
      {total > ROWS && <p className="dim">{t("showing", { n: num(Math.min(ROWS, rows.length)), total: num(total) })}</p>}
    </>
  );
}

function SystemList({ rows }: { rows: SystemChange[] }) {
  return (
    <ul className="table">
      {rows.slice(0, ROWS).map((s) => (
        <li key={s.area + s.name}>
          <span className="dim">{t(s.kind === "added" ? "isNew" : s.kind === "removed" ? "gone" : "modified")}</span>
          <span>
            <span className="full">{s.name}</span>
            <span className="dim small">{t(`a_${s.area}` as Key)}{s.area === "package" && s.before && s.after ? ` · ${s.before} → ${s.after}` : ""}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Bytes written and freed over the session. The list below says the same in words. */
function Chronology({ r }: { r: TraceReport }) {
  const start = r.session.started;
  const length = Math.max(1, (r.session.ended ?? start) - start);
  const n = Math.min(120, Math.max(12, length));
  const up = new Array<number>(n).fill(0);
  const down = new Array<number>(n).fill(0);
  for (const e of r.timeline) {
    if (e.group !== "session") continue;
    const i = Math.min(n - 1, Math.max(0, Math.floor(((e.time - start) / length) * n)));
    if (e.delta > 0) up[i] += e.delta; else down[i] -= e.delta;
  }
  const max = Math.max(1, ...up, ...down);
  const h = (v: number) => (v === 0 ? 0 : Math.max(1.5, (v / max) * 38));
  const w = 1000 / n;
  return (
    <figure className="chrono">
      <svg viewBox="0 0 1000 84" preserveAspectRatio="none" role="img" aria-label={t("chronoLabel", { n: bytes(up.reduce((a, b) => a + b, 0)) })}>
        {up.map((v, i) => (
          <g key={i}>
            {v > 0 && <rect className="gain" x={i * w + 1} width={w - 2} y={42 - h(v)} height={h(v)} />}
            {down[i] > 0 && <rect className="loss" x={i * w + 1} width={w - 2} y={42} height={h(down[i])} />}
          </g>
        ))}
        <line className="axis" x1="0" x2="1000" y1="42" y2="42" />
      </svg>
      <figcaption className="who dim small"><span>{clock(start)}</span><span>{clock(start + length)}</span></figcaption>
    </figure>
  );
}

function Report({ id, onError, onDeleted }: { id: number; onError(e: unknown): void; onDeleted(): void }) {
  const [r, setR] = useState<TraceReport | null>(null);
  const [left, setLeft] = useState<Residue | null>(null);
  const [hide, setHide] = useState(true);
  const [saved, setSaved] = useState(false);
  useEffect(() => { call("trace", { id }).then(setR, onError); }, [id, onError]);
  if (!r) return <p className="wait">{t("loading")}</p>;
  const s = r.session;
  const mine = r.changes.filter((c) => c.group === "session");
  const other = r.changes.filter((c) => c.group === "background");
  // The engine sends the session's changes first, so only those can be cut off last.
  const cut = r.total_changes - r.changes.length;
  const events = r.timeline.filter((e) => e.group === "session");
  const save = async () => {
    const output = await pickReportPath(`ghosttrace-${s.id}.html`);
    if (!output) return;
    const format = output.endsWith(".md") ? "markdown" : output.endsWith(".json") ? "json" : "html";
    await call("trace_report", { id, format, anonymize: hide, output });
    setSaved(true);
  };
  return (
    <>
      <header className="head">
        <div>
          <h1>{title(s)}</h1>
          <p className="dim">{date(s.started, true)} · {elapsed((s.ended ?? s.started) - s.started)}</p>
        </div>
      </header>
      <div className={`figure ${tone(r.totals.bytes)}`}>{signed(r.totals.bytes)}</div>
      <p className="dim">{t("counts", { c: num(r.totals.created), m: num(r.totals.modified), r: num(r.totals.removed) })}</p>
      <p className="caveat">{t(r.live ? "traceCaveat" : "traceNotLive")}{r.unread > 0 && ` ${t("issues", { n: num(r.unread) })}.`}{r.recoveries > 0 && ` ${t("recoveries")}`}</p>

      <section>
        <h2>{t("systemChanges")}</h2>
        {r.system.length ? <SystemList rows={r.system} /> : <p className="dim">{t("systemNone")}</p>}
      </section>
      <section>
        <h2>{t("traceFiles")}</h2>
        {mine.length ? <Files rows={mine} total={mine.length + (other.length ? 0 : cut)} /> : <p className="dim">{t("nothingChanged")}</p>}
      </section>
      {events.length > 0 && (
        <section>
          <h2>{t("chronology")}</h2>
          <Chronology r={r} />
          <details><summary>{t("eventList", { n: num(events.length) })}</summary><ul className="events">{events.slice(0, ROWS).map((e, i) => <EventRow key={i} e={e} />)}</ul></details>
        </section>
      )}
      {r.total_transient > 0 && (
        <section>
          <h2>{t("transient")}</h2>
          <p className="dim">{t("transientHow")}</p>
          <ul className="events">{r.transient.map((e) => <EventRow key={e.path} e={e} />)}</ul>
        </section>
      )}
      {other.length > 0 && (
        <section>
          <h2>{t("background")}</h2>
          <p className="dim">{t("backgroundHow")}</p>
          <details><summary>{t("backgroundShow", { n: num(other.length + cut), size: signed(r.background.bytes) })}</summary><Files rows={other} total={other.length + cut} /></details>
        </section>
      )}
      <section className="residue">
        <h2>{t("residue")}</h2>
        <p className="dim">{t("residueHow")}</p>
        <button onClick={() => call("trace_residue", { id }).then(setLeft, onError)}>{t("residueCheck")}</button>
        {left && (left.left.length + left.system.length === 0
          ? <p role="status">{t("residueNone")}</p>
          : <>
              <p role="status"><b>{t("residueSome", { size: bytes(left.bytes), files: fileCount(left.files) })}</b></p>
              <SystemList rows={left.system} />
              <ul className="table">
                {left.left.slice(0, ROWS).map((i) => (
                  <li key={i.path}>
                    <span className="qty">{bytes(i.bytes)}</span>
                    <span><span className="full">{i.path}{i.dir && "/"}</span>{i.group === "background" && <span className="dim small">{t("background")}</span>}</span>
                    {desktop && <button className="quiet" onClick={() => void reveal("/", i.path)}>{t("reveal")}</button>}
                  </li>
                ))}
              </ul>
            </>)}
      </section>
      <section>
        <h2>{t("report")}</h2>
        <label><input type="checkbox" checked={hide} onChange={(e) => setHide(e.target.checked)} /> {t("anonymize")}</label>
        <div className="line">
          <button onClick={() => save().catch(onError)}>{t("report")}</button>
          <Careful label={t("deleteSession")} question={t("deleteSessionSure")} onConfirm={() => call("trace_delete", { id }).then(onDeleted, onError)} />
        </div>
        {saved && <p role="status">{t("reportSaved")}</p>}
      </section>
    </>
  );
}
