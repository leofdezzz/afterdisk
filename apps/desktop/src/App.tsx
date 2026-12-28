import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { call, pickFolder, type Film, type Job, type Location, type Overview, type Settings, type Snapshot } from "./api.ts";
import { DiskMap, type ColorMode } from "./DiskMap.tsx";
import { bytes, num, setLanguage, signed, t } from "./i18n.ts";
import { Rail, SelectionBar, TABS, type Tab } from "./Rail.tsx";
import { ReportDialog, SettingsDialog } from "./Dialogs.tsx";
import { Timeline } from "./Timeline.tsx";
import { Trace } from "./Trace.tsx";
import { sizeAt } from "./treemap.ts";

const DETAIL = 900;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function App() {
  const [overview, setOverview] = useState<Overview | null>(null);
  const [current, setCurrent] = useState<number | null>(() => Number(localStorage.getItem("location")) || null);
  const [snaps, setSnaps] = useState<Snapshot[]>([]);
  const [film, setFilm] = useState<Film | null>(null);
  /** The location `snaps` and `film` belong to. */
  const [loaded, setLoaded] = useState<number | null>(null);
  const [path, setPath] = useState("");
  const [anchor, setBase] = useState(0);
  const [frame, setFrame] = useState(0);
  const [settled, setSettled] = useState(0);
  // Comparisons always run forward in time: a cursor moved before the anchor takes
  // the baseline along, and gives it back on the way forward.
  const base = Math.min(anchor, Math.floor(frame));
  const [playing, setPlaying] = useState(false);
  const [loading, setLoading] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("story");
  const [mode, setMode] = useState<ColorMode>("change");
  const [job, setJob] = useState<Job | null>(null);
  const [notice, setNotice] = useState<{ text: string; error?: boolean } | null>(null);
  const [dialog, setDialog] = useState<"settings" | "report" | null>(null);
  const [tracing, setTracing] = useState(false);
  const fail = useCallback((e: unknown) => setNotice({ text: message(e), error: true }), []);

  const refresh = useCallback(async () => {
    const o = await call("overview", {});
    setLanguage(o.settings.language);
    const theme = o.settings.theme;
    if (theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
    setOverview(o);
    return o;
  }, []);
  useEffect(() => { refresh().catch(fail); }, [refresh, fail]);

  const patchSettings = useCallback(async (patch: Partial<Settings>) => {
    const o = await call("overview", {});
    await call("save_settings", { ...o.settings, ...patch });
    await refresh();
  }, [refresh]);
  // A recording outlives the window that started it: return to it.
  useEffect(() => { call("trace_status", {}).then((s) => s.stage !== "idle" && setTracing(true), fail); }, [fail]);

  const location: Location | null =
    overview?.locations.find((l) => l.id === current) ?? overview?.locations.find((l) => l.captures > 0) ?? null;
  const id = location?.id ?? null;

  /** Loads history and the film for a folder; keeps the markers when only the folder changes. */
  const load = useCallback(async (loc: number, folder: string, keep: boolean) => {
    setLoading(true);
    try {
      const s = await call("snapshots", { id: loc });
      const f = s.length ? await call("film", { location: loc, path: folder, detail: DETAIL }) : null;
      setSnaps(s);
      setFilm(f);
      setLoaded(loc);
      setPath(folder);
      setSelected(null);
      if (!keep) {
        const last = Math.max(0, s.length - 1);
        // Open on something worth seeing: the last week, or the previous capture.
        const week = s.findLastIndex((x) => x.taken_at <= (s[last]?.taken_at ?? 0) - 7 * 86400);
        setBase(week >= 0 ? week : 0);
        setFrame(last);
        setSettled(last);
      }
    } catch (e) {
      fail(e);
    } finally {
      setLoading(false);
    }
  }, [fail]);

  useEffect(() => {
    if (id === null) return;
    localStorage.setItem("location", String(id));
    setPlaying(false);
    setFilm(null);
    setSnaps([]);
    void load(id, "", false);
  }, [id, load]);

  const zoom = useCallback((p: string) => { if (id !== null) void load(id, p, true); }, [id, load]);
  const settle = useCallback((f: number) => { setPlaying(false); setFrame(f); setSettled(f); }, []);

  // --- captures ---
  const watching = job !== null && !job.finished;
  const poll = useCallback(async () => {
    const j = await call("job", {});
    setJob(j);
    if (!j?.finished) return;
    if (j.error) setNotice(j.cancelled ? { text: t("cancelled") } : { text: j.error, error: true });
    const o = await refresh();
    if (j.snapshot) {
      const list = await call("snapshots", { id: j.location });
      const prev = list.at(-2);
      const daily = o.settings.capture_every_hours === 24 ? ` ${t("autoOn")}` : "";
      setNotice({ text: prev ? t("captured", { delta: signed(j.snapshot.alloc - prev.alloc) }) : t("capturedFirst") + daily });
      setCurrent(j.location);
      if (j.location === id) await load(j.location, "", false);
    }
  }, [id, load, refresh]);
  useEffect(() => {
    if (!watching) return;
    const h = setTimeout(() => poll().catch(fail), 200);
    return () => clearTimeout(h);
  }, [job, watching, poll, fail]);
  // Automatic captures start on their own; notice them.
  useEffect(() => {
    if (watching) return;
    const h = setInterval(() => void call("job", {}).then((j) => j && !j.finished && setJob(j), () => {}), 15000);
    return () => clearInterval(h);
  }, [watching]);

  const capture = useCallback(async (loc: number) => {
    try {
      setNotice(null);
      await call("capture", { location: loc });
      // A small folder may already be done: handle the result, not just the state.
      await poll();
    } catch (e) { fail(e); }
  }, [fail, poll]);
  const watch = useCallback(async (p: string | null) => {
    if (!p) return;
    try {
      const l = await call("add_location", { path: p });
      await refresh();
      if (l.captures) setCurrent(l.id);
      await capture(l.id);
    } catch (e) { fail(e); }
  }, [capture, refresh, fail]);
  const sample = useCallback(async () => {
    try {
      const l = await call("install_demo", {});
      await refresh();
      setCurrent(l.id);
    } catch (e) { fail(e); }
  }, [refresh, fail]);

  // --- playback ---
  const position = useRef(frame);
  position.current = frame;
  useEffect(() => {
    if (!playing) return;
    const last = snaps.length - 1;
    const start = position.current >= last - 0.01 ? 0 : position.current;
    if (start === 0) setBase(0);
    // Whole history in about ten seconds, but never a slideshow.
    const speed = Math.max(last / 10, 0.8);
    let raf = 0;
    let began = 0;
    let told = 0;
    setSettled(Math.floor(start));
    const step = (now: number) => {
      began ||= now;
      const f = start + ((now - began) / 1000) * speed;
      if (f >= last) return settle(last);
      setFrame(f);
      // The story follows along, at a pace that can be read.
      if (now - told > 900) { told = now; setSettled(Math.floor(f)); }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [playing, snaps.length, settle]);
  const togglePlay = useCallback(() => {
    if (playing) settle(Math.round(position.current));
    else if (snaps.length > 1) setPlaying(true);
  }, [playing, settle, snaps.length]);

  // --- keyboard ---
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (dialog || e.ctrlKey || e.metaKey || e.altKey) return;
      if (el.matches("input, textarea, select")) {
        if (e.key === "Escape") el.blur();
        return;
      }
      if (tracing) {
        if (e.key === "Escape") setTracing(false);
        return;
      }
      const last = snaps.length - 1;
      const at = Math.round(position.current);
      const actions: Record<string, () => void> = {
        ArrowLeft: () => (e.shiftKey ? setBase(Math.max(0, base - 1)) : settle(Math.max(0, at - 1))),
        ArrowRight: () => (e.shiftKey ? setBase(Math.min(at, base + 1)) : settle(Math.min(last, at + 1))),
        Backspace: () => { if (path) zoom(path.split("/").slice(0, -1).join("/")); },
        Escape: () => setSelected(null),
        "/": () => { setTab("changes"); setTimeout(() => document.getElementById("filter")?.focus()); },
        c: () => { if (location && !location.demo && !watching) void capture(location.id); },
        ",": () => setDialog("settings"),
        "1": () => setTab(TABS[0]), "2": () => setTab(TABS[1]), "3": () => setTab(TABS[2]), "4": () => setTab(TABS[3]),
        t: () => { setPlaying(false); setTracing(true); },
      };
      if (e.key === " " && !el.matches("button, summary")) actions[" "] = togglePlay;
      const act = actions[e.key];
      if (act && last >= 0) { e.preventDefault(); act(); }
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [dialog, tracing, snaps.length, base, path, location, watching, settle, zoom, capture, togglePlay]);

  const sizes = useMemo(() => film?.nodes[0].sizes ?? [], [film]);
  if (!overview) return notice ? <Notice {...notice} onClose={() => { setNotice(null); refresh().catch(fail); }} /> : null;

  const ready = location && loaded === id && film && snaps.length > 0 && sizes.length === snaps.length;
  const a = snaps[Math.min(anchor, settled, snaps.length - 1)];
  const b = snaps[Math.min(settled, snaps.length - 1)];
  const nodeDir = (p: string) => {
    if (!film) return false;
    const rel = film.path ? p.slice(film.path.length + 1) : p;
    let i = 0;
    for (const part of rel.split("/")) {
      const k = film.nodes.findIndex((n, j) => j > 0 && n.parent === i && n.name === part);
      if (k < 0) return false;
      i = k;
    }
    return film.nodes[i].dir;
  };

  return (
    <div className="app">
      {location && (
        <header className="top">
          <Places overview={overview} location={location} onPick={(l) => (l.captures ? setCurrent(l.id) : void capture(l.id))}
            onWatch={(p) => void watch(p)} onSample={() => void sample()} />
          <nav className="crumbs" aria-label={t("contents")}>
            {path.split("/").filter(Boolean).map((part, i, all) => (
              <button key={i} disabled={i === all.length - 1} onClick={() => zoom(all.slice(0, i + 1).join("/"))}>{part}</button>
            ))}
            {path && <button className="up" onClick={() => zoom("")} title={`${t("up")} (Backspace)`}>✕</button>}
          </nav>
          {location.demo && <span className="sample">{t("sampleLong")}</span>}
          <span className="grow" />
          <button className="quiet" aria-pressed={tracing} onClick={() => { setPlaying(false); setTracing(!tracing); }}>{t("trace")}</button>
          <button className="quiet" onClick={() => setDialog("report")} disabled={tracing || snaps.length < 2}>{t("report")}</button>
          <button className="quiet" onClick={() => setDialog("settings")}>{t("settings")}</button>
          {!location.demo && <button className="primary" disabled={watching} onClick={() => void capture(location.id)}>{t("capture")}</button>}
        </header>
      )}
      {watching && job && <Progress job={job} onChanged={() => void poll()} />}
      {notice && <Notice {...notice} onClose={() => setNotice(null)} />}
      {tracing ? (
        <Trace overview={overview} onClose={() => setTracing(false)} onError={fail} />
      ) : !location ? (
        !watching && <Welcome overview={overview} onTrace={() => setTracing(true)} onWatch={(p) => void watch(p)} onSample={() => void sample()} />
      ) : ready ? (
        <>
          <main className={loading ? "stage loading" : "stage"}>
            <div className="canvas">
              <DiskMap film={film} frame={frame} base={base} mode={mode} place={path || location.path} selected={selected} onSelect={setSelected} onZoom={zoom} />
              <div className="legend">
                <div className="switch" role="group">
                  {(["change", "age"] as const).map((m) => (
                    <button key={m} aria-pressed={mode === m} onClick={() => setMode(m)}>{t(m === "change" ? "colorChange" : "colorAge")}</button>
                  ))}
                </div>
                {mode === "change" ? (
                  <><i className="k add" />{t("legendAdded")}<i className="k free" />{t("legendFreed")}<i className="k" />{t("legendSame")}</>
                ) : (
                  <><i className="k new" />{t("legendRecent")}<i className="k" />{t("legendOld")}</>
                )}
                <span className="grow" />
                {selected && <SelectionBar location={location} path={selected} dir={nodeDir(selected)} onZoom={zoom} />}
              </div>
            </div>
            <Rail tab={tab} onTab={setTab} location={location} a={a} b={b} only={snaps.length < 2} path={path}
              now={sizeAt(film, 0, frame)} before={sizeAt(film, 0, base)} selected={selected}
              onSelect={setSelected} onZoom={zoom} onError={fail} settings={overview.settings} onSettings={patchSettings} />
          </main>
          <Timeline snaps={snaps} sizes={sizes} base={base} frame={frame} playing={playing}
            onBase={(i) => setBase(Math.min(i, Math.floor(frame)))} onFrame={(f) => { setPlaying(false); setFrame(f); }} onSettle={settle} onPlay={togglePlay} />
        </>
      ) : (
        <p className="wait">{loading && t("loading")}</p>
      )}
      {dialog === "settings" && (
        <SettingsDialog overview={overview} location={location} snapshot={b ?? null} onClose={() => setDialog(null)} onError={fail}
          onChanged={async (reload) => {
            const o = await refresh();
            if (!reload) return;
            const still = o.locations.find((l) => l.id === id);
            if (still) await load(still.id, "", false);
            else setCurrent(null);
          }} />
      )}
      {dialog === "report" && location && a && b && (
        <ReportDialog location={location} a={a} b={b} onClose={() => setDialog(null)} onError={fail}
          onDone={() => { setDialog(null); setNotice({ text: t("reportSaved") }); }} />
      )}
    </div>
  );
}

function Notice({ text, error, onClose }: { text: string; error?: boolean; onClose(): void }) {
  return (
    <div className={error ? "notice error" : "notice"} role={error ? "alert" : "status"}>
      <span>{error && <b>{t("failed")}. </b>}{text}</span>
      <button className="quiet" onClick={onClose}>{t("dismiss")}</button>
    </div>
  );
}

function Progress({ job, onChanged }: { job: Job; onChanged(): void }) {
  const { files, bytes: seen, current } = job.progress;
  return (
    <div className="progress" role="status">
      <b>{job.paused ? t("paused") : t("capturing")}</b>
      <span className="num">{t("files", { n: num(files) })} · {bytes(seen)}</span>
      <span className="path">{current}</span>
      <button className="quiet" onClick={() => void call("pause", { paused: !job.paused }).then(onChanged)}>{t(job.paused ? "resume" : "pause")}</button>
      <button className="quiet" onClick={() => void call("cancel", {}).then(onChanged)}>{t("cancel")}</button>
    </div>
  );
}

function Mark({ size }: { size: number }) {
  return (
    <svg className="mark" viewBox="0 0 64 64" width={size} height={size} aria-hidden="true">
      <circle cx="32" cy="32" r="30" className="grown" />
      <circle cx="25" cy="39" r="20.5" className="past" />
      <circle cx="25" cy="39" r="5" className="hub" />
    </svg>
  );
}

interface PlacesProps {
  overview: Overview; location: Location;
  onPick(l: Location): void; onWatch(p: string | null): void; onSample(): void;
}

function Places({ overview, location, onPick, onWatch, onSample }: PlacesProps) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !root.current?.contains(e.target as Node)) setOpen(false);
    };
    addEventListener("pointerdown", close);
    addEventListener("keydown", close);
    return () => { removeEventListener("pointerdown", close); removeEventListener("keydown", close); };
  }, [open]);
  const pick = (f: () => void) => () => { setOpen(false); f(); };
  return (
    <div className="places" ref={root}>
      <button className="current" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Mark size={20} /><b>{location.demo ? t("sample") : location.path}</b><span aria-hidden="true">▾</span>
      </button>
      {open && (
        <div className="menu">
          <h2>{t("locations")}</h2>
          {overview.locations.map((l) => (
            <button key={l.id} aria-current={l.id === location.id} onClick={pick(() => onPick(l))}>
              <span>{l.demo ? t("sample") : l.path}</span><span className="dim">{num(l.captures)}</span>
            </button>
          ))}
          <h2>{t("addLocation")}</h2>
          <Candidates overview={overview} onWatch={(p) => { setOpen(false); onWatch(p); }} />
          {!overview.locations.some((l) => l.demo) && <button onClick={pick(onSample)}>{t("trySample")}</button>}
        </div>
      )}
    </div>
  );
}

function Candidates({ overview, onWatch }: { overview: Overview; onWatch(p: string | null): void }) {
  const known = new Set(overview.locations.map((l) => l.path));
  return (
    <>
      {overview.home && !known.has(overview.home) && (
        <button onClick={() => onWatch(overview.home)}><span>{t("home")}</span><span className="dim path">{overview.home}</span></button>
      )}
      {overview.volumes.filter((v) => !known.has(v.path)).map((v) => (
        <button key={v.path} onClick={() => onWatch(v.path)}>
          <span>{v.path}</span><span className="dim">{t("freeOf", { free: bytes(v.free), total: bytes(v.total) })}</span>
        </button>
      ))}
      <button onClick={() => void pickFolder().then(onWatch)}>{t("chooseFolder")}</button>
    </>
  );
}

function Welcome({ overview, onWatch, onSample, onTrace }: { overview: Overview; onTrace(): void; onWatch(p: string | null): void; onSample(): void }) {
  return (
    <main className="welcome">
      <div className="hero"><Mark size={280} /></div>
      <div>
        <h1>{t("tagline")}</h1>
        <p>{t("welcome")}</p>
        <p className="dim">{t("welcomeHow")}</p>
        <h2>{t("chooseStart")}</h2>
        <div className="choices">
          <Candidates overview={overview} onWatch={onWatch} />
          <button onClick={onSample}><span>{t("trySample")}</span></button>
          <button onClick={onTrace}><span>{t("traceTitle")}</span><span className="dim">{t("trace")}</span></button>
        </div>
      </div>
    </main>
  );
}
