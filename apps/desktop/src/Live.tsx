import { useEffect, useState } from "react";
import { call, type LiveEvent, type Location, type Settings, type WatchState } from "./api.ts";
import { bytes, clock, fileCount, num, signed, t } from "./i18n.ts";

const tone = (d: number) => (d > 0 ? "add" : d < 0 ? "free" : "same");

/** What the user can conclude from a writer: it had the file open, no more. */
export const writerText = (w: { name: string; pid: number }) => t("openIn", { who: w.name, pid: w.pid });

export function EventRow({ e }: { e: LiveEvent }) {
  const label = e.kind === "renamed" ? "moved" : e.kind;
  return (
    <li className="event">
      <span className="who">
        <span title={e.path}><span className="dim">{t(label)}</span> {e.path.split("/").pop() || e.path}{e.dir && "/"}</span>
        <b className={`qty ${tone(e.delta)}`}>{signed(e.delta)}</b>
      </span>
      <span className="path">{clock(e.time)} · {e.path}{e.from && ` · ${t("movedFrom", { path: e.from })}`}</span>
      {(e.files > 1 || e.writer || e.recovered) && (
        <span className="path">{[
          e.files > 1 && fileCount(e.files),
          e.writer && writerText(e.writer),
          e.recovered && t("recovered"),
        ].filter(Boolean).join(" · ")}</span>
      )}
    </li>
  );
}

interface Props {
  location: Location; settings: Settings;
  onSettings(patch: Partial<Settings>): Promise<void>; onSelect(p: string): void; onError(e: unknown): void;
}

export function Live({ location, settings, onSettings, onSelect, onError }: Props) {
  const [w, setW] = useState<WatchState | null>(null);
  const on = settings.watch === location.id;
  useEffect(() => {
    if (!on) return setW(null);
    let live = true;
    let timer = 0;
    const look = () => call("watch_state", {}).then((v) => {
      if (!live) return;
      setW(v);
      timer = window.setTimeout(look, 1000);
    }, (e) => live && onError(e));
    void look();
    return () => { live = false; clearTimeout(timer); };
  }, [on, location.id, onError]);
  if (location.demo) return <p className="empty">{t("liveSample")}</p>;
  const toggle = <button className={on ? "" : "primary"} onClick={() => onSettings({ watch: on ? null : location.id }).catch(onError)}>{t(on ? "liveStop" : "liveStart")}</button>;
  if (!on) {
    return (
      <section className="start">
        <h2>{t("liveOff")}</h2>
        <p>{t("liveHow")}</p>
        <p>{toggle}</p>
      </section>
    );
  }
  const s = w?.state;
  if (!s) {
    return <section className="start"><p className={w?.error ? "" : "dim"}>{w?.error ?? t("liveStarting")}</p><p>{toggle}</p></section>;
  }
  const folders = s.folders.filter((f) => f.churn > 0).slice(0, 5);
  const max = Math.max(1, ...folders.map((f) => f.churn));
  return (
    <>
      <section>
        <div className="who"><h2>{t("liveSince", { time: clock(s.since) })}</h2><b className={`qty ${tone(s.delta)}`}>{signed(s.delta)}</b></div>
        <p className="dim">{t("counts", { c: num(s.created), m: num(s.modified), r: num(s.removed) })}</p>
        {s.mode === "polling" && <p className="dim">{t("polling", { why: s.reason ?? "" })}</p>}
        {s.recoveries > 0 && <p className="dim">{t("recoveries")}</p>}
        <p>{toggle}</p>
      </section>
      {s.alerts.length > 0 && (
        <section>
          <h2>{t("alerts")}</h2>
          {s.alerts.slice(-3).reverse().map((a) => (
            <article key={`${a.time}${a.kind}`}>
              <h3>{a.kind === "growth" ? t("alertGrowth", { n: bytes(a.amount) }) : t("alertDeletions", { n: num(a.amount) })}</h3>
              <p>{clock(a.time)} · {a.path || location.path}</p>
            </article>
          ))}
        </section>
      )}
      {folders.length > 0 && (
        <section>
          <h2>{t("busiest")}</h2>
          <ul className="causes">
            {folders.map((f) => (
              <li key={f.path}>
                <button onClick={() => onSelect(f.path)}>
                  <span className="who"><b title={f.path}>{f.path.split("/").pop() || location.path}</b><b className={`qty ${tone(f.delta)}`}>{signed(f.delta)}</b></span>
                  <span className="path">{f.path}</span>
                  <span className="bar" style={{ width: `${(f.churn / max) * 100}%` }} />
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section>
        <h2>{t("lately")}</h2>
        {s.recent.length === 0 && <p className="dim">{t("liveQuiet")}</p>}
        <ul className="events">{s.recent.slice(0, 80).map((e, i) => <EventRow key={i} e={e} />)}</ul>
      </section>
    </>
  );
}
