import { useEffect, useRef, useState, type ReactNode } from "react";
import { call, pickReportPath, type Location, type Overview, type Settings, type Snapshot } from "./api.ts";
import { bytes, date, num, t, type Key } from "./i18n.ts";

function Dialog({ title, onClose, children }: { title: string; onClose(): void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => ref.current?.showModal(), []);
  // Close on a click that begins and ends outside, not when a drag or a shifting layout ends there.
  const outside = useRef(false);
  return (
    <dialog ref={ref} onClose={onClose} aria-label={title} onPointerDown={(e) => { outside.current = e.target === ref.current; }}
      onClick={(e) => outside.current && e.target === ref.current && onClose()}>
      <header><h1>{title}</h1><button className="quiet" onClick={onClose}>{t("close")}</button></header>
      <div className="body">{children}</div>
    </dialog>
  );
}

/** Two-step button for anything that cannot be undone. */
export function Careful({ label, question, onConfirm }: { label: string; question: string; onConfirm(): void }) {
  const [asking, ask] = useState(false);
  if (!asking) return <button className="quiet danger" onClick={() => ask(true)}>{label}</button>;
  return (
    <div className="ask" role="alert">
      <span>{question}</span>
      <button onClick={() => ask(false)}>{t("keep")}</button>
      <button className="danger" onClick={onConfirm}>{t("confirm")}</button>
    </div>
  );
}

const SHORTCUTS: [string, Key][] = [
  ["Space", "k_play"], ["← →", "k_step"], ["Shift ← →", "k_base"], ["Backspace", "k_up"],
  ["/", "k_filter"], ["C", "k_capture"], ["1 2 3 4", "k_tabs"], ["T", "k_trace"],
];

export function SettingsDialog(p: {
  overview: Overview; location: Location | null; snapshot: Snapshot | null;
  onClose(): void; onChanged(reload: boolean): Promise<void>; onError(e: unknown): void;
}) {
  const s = p.overview.settings;
  const run = (work: () => Promise<unknown>, reload: boolean, close = false) => {
    work().then(() => p.onChanged(reload)).then(() => close && p.onClose(), p.onError);
  };
  const save = (patch: Partial<Settings>) => run(() => call("save_settings", { ...s, ...patch }), false);
  const [excludes, setExcludes] = useState(p.location?.options.excludes.join("\n") ?? "");
  const [note, setNote] = useState(p.snapshot?.note ?? "");
  const choice = <T extends string | number>(id: string, label: string, value: T, options: [T, string][], set: (v: T) => void) => (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <select id={id} value={value} onChange={(e) => set(options.find((o) => String(o[0]) === e.target.value)![0])}>
        {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
    </div>
  );
  return (
    <Dialog title={t("settings")} onClose={p.onClose}>
      {choice("theme", t("theme"), s.theme, [["system", t("system")], ["light", t("light")], ["dark", t("dark")]], (theme) => save({ theme }))}
      {choice("language", t("language"), s.language, [["system", t("system")], ["en", "English"], ["es", "Español"]], (language) => save({ language }))}
      {choice("auto", t("automatic"), s.capture_every_hours, [[0, t("never")], [6, t("hours6")], [24, t("hours24")], [168, t("hours168")]],
        (capture_every_hours) => save({ capture_every_hours }))}
      <div className="field">
        <label><input type="checkbox" checked={s.retention.enabled} onChange={(e) => save({ retention: { ...s.retention, enabled: e.target.checked } })} /> {t("retention")}</label>
        <p className="dim">{t("retentionHow", { a: s.retention.all_days, b: s.retention.daily_days })}</p>
      </div>
      <div className="field">
        <label><input type="checkbox" checked={s.notify} onChange={(e) => save({ notify: e.target.checked })} /> {t("notifyMe")}</label>
        <p className="dim">{t("notifyHow")}</p>
      </div>
      {s.notify && choice("growth", t("growthAlert"), s.alerts.growth_per_minute,
        [[0, t("never")], ...([0.5, 2, 10].map((g) => [g * 2 ** 30, bytes(g * 2 ** 30)] as [number, string]))],
        (growth_per_minute) => save({ alerts: { ...s.alerts, growth_per_minute } }))}
      {s.notify && choice("removed", t("removedAlert"), s.alerts.removed_in_ten_seconds,
        [[0, t("never")], ...([500, 2000, 10000].map((n) => [n, num(n)] as [number, string]))],
        (removed_in_ten_seconds) => save({ alerts: { ...s.alerts, removed_in_ten_seconds } }))}
      {p.location && !p.location.demo && (
        <div className="field">
          <label htmlFor="excludes">{t("excludes", { place: p.location.path })}</label>
          <textarea id="excludes" rows={3} value={excludes} spellCheck={false} onChange={(e) => setExcludes(e.target.value)} />
          <p className="dim">{t("excludesHow")}</p>
          <button onClick={() => run(() => call("set_excludes", {
            location: p.location!.id, excludes: excludes.split("\n").map((x) => x.trim()).filter(Boolean),
          }), false)}>{t("save")}</button>
        </div>
      )}
      {p.snapshot && (
        <section>
          <h2>{t("thisCapture")} · {date(p.snapshot.taken_at, true)}</h2>
          <div className="field">
            <label htmlFor="note">{t("note")}</label>
            <div className="line">
              <input id="note" value={note} maxLength={120} onChange={(e) => setNote(e.target.value)} />
              <button onClick={() => run(() => call("annotate", { id: p.snapshot!.id, note, pinned: p.snapshot!.pinned }), true)}>{t("save")}</button>
            </div>
          </div>
          <div className="field">
            <label><input type="checkbox" checked={p.snapshot.pinned}
              onChange={(e) => run(() => call("annotate", { id: p.snapshot!.id, note, pinned: e.target.checked }), true)} /> {t("pin")}</label>
          </div>
          <Careful label={t("deleteCapture")} question={t("deleteSure")}
            onConfirm={() => run(() => call("delete_snapshot", { id: p.snapshot!.id }), true, true)} />
        </section>
      )}
      <section>
        <h2>{t("history")}</h2>
        <p className="dim">{t("historyAt", { size: bytes(p.overview.database.bytes), path: p.overview.database.path })}</p>
        {p.location && (
          <Careful label={t("forget")} question={t("forgetSure", { n: num(p.location.captures) })}
            onConfirm={() => run(() => call("remove_location", { id: p.location!.id }), true, true)} />
        )}
      </section>
      <section>
        <h2>{t("shortcuts")}</h2>
        <dl>{SHORTCUTS.map(([k, label]) => <div key={k}><dt><kbd>{k}</kbd></dt><dd>{t(label)}</dd></div>)}</dl>
      </section>
      <p className="dim">Afterdisk {p.overview.version} · MPL-2.0</p>
    </Dialog>
  );
}

export function ReportDialog(p: { location: Location; a: Snapshot; b: Snapshot; onClose(): void; onDone(): void; onError(e: unknown): void }) {
  const [hide, setHide] = useState(true);
  const go = async () => {
    const day = new Date(p.b.taken_at * 1000).toLocaleDateString("sv");
    const output = await pickReportPath(`afterdisk-${day}.html`);
    if (!output) return;
    const format = output.endsWith(".md") ? "markdown" : output.endsWith(".json") ? "json" : "html";
    await call("report", { location: p.location.id, from: p.a.id, to: p.b.id, format, anonymize: hide, output });
    p.onDone();
  };
  return (
    <Dialog title={t("report")} onClose={p.onClose}>
      <p>{t("fromTo", { a: date(p.a.taken_at, true), b: date(p.b.taken_at, true) })}</p>
      <div className="field"><label><input type="checkbox" checked={hide} onChange={(e) => setHide(e.target.checked)} /> {t("anonymize")}</label></div>
      <button className="primary" onClick={() => go().catch(p.onError)}>{t("save")}</button>
    </Dialog>
  );
}
