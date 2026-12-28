import { useEffect, useRef, useState } from "react";
import type { Snapshot } from "./api.ts";
import { bytes, date, signed, t } from "./i18n.ts";

interface Props {
  snaps: Snapshot[];
  /** Size of the folder being viewed, per capture. */
  sizes: number[];
  base: number;
  frame: number;
  playing: boolean;
  onBase(i: number): void;
  onFrame(f: number): void;
  onSettle(f: number): void;
  onPlay(): void;
}

const PAD = { left: 18, right: 18, top: 16, bottom: 24 };
const HEIGHT = 116;

export function Timeline({ snaps, sizes, base, frame, playing, onBase, onFrame, onSettle, onPlay }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(600);
  const drag = useRef<"base" | "frame" | null>(null);
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => setWidth(Math.max(200, e.contentRect.width)));
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, []);

  const n = snaps.length;
  const values = sizes.map((s) => Math.max(0, s));
  const [t0, t1] = [snaps[0].taken_at, snaps[n - 1].taken_at];
  const [lo, hi] = [Math.min(...values), Math.max(...values)];
  const range = Math.max(hi - lo, hi * 0.01, 1);
  const time = (f: number) => {
    const i = Math.min(Math.floor(f), n - 1);
    const next = snaps[Math.min(i + 1, n - 1)].taken_at;
    return snaps[i].taken_at + (next - snaps[i].taken_at) * (f - i);
  };
  const xt = (at: number) => (t1 === t0 ? width / 2 : PAD.left + ((at - t0) / (t1 - t0)) * (width - PAD.left - PAD.right));
  const x = (f: number) => xt(time(f));
  const y = (v: number) => HEIGHT - PAD.bottom - ((v - lo) / range) * (HEIGHT - PAD.top - PAD.bottom);
  const value = (f: number) => {
    const i = Math.min(Math.floor(f), n - 1);
    return values[i] + ((values[i + 1] ?? values[i]) - values[i]) * (f - i);
  };
  const frameAt = (px: number) => {
    const at = t0 + ((px - PAD.left) / (width - PAD.left - PAD.right)) * (t1 - t0);
    if (n < 2 || at <= t0) return 0;
    if (at >= t1) return n - 1;
    const i = snaps.findIndex((s) => s.taken_at > at) - 1;
    return i + (at - snaps[i].taken_at) / (snaps[i + 1].taken_at - snaps[i].taken_at);
  };

  const line = values.map((v, i) => `${x(i)},${y(v)}`).join(" ");
  // The area between the curve and its level at the baseline: growth above, relief below.
  const [f0, f1] = base <= frame ? [base, frame] : [frame, base];
  const inner = snaps.map((_, i) => i).filter((i) => i > f0 && i < f1);
  const curve = [f0, ...inner, f1].map((f) => `${x(f)},${y(value(f))}`).join(" ");
  const level = y(values[base]);
  const area = `${x(f0)},${level} ${curve} ${x(f1)},${level}`;

  const move = (e: React.PointerEvent) => {
    const px = e.clientX - box.current!.getBoundingClientRect().left;
    const f = frameAt(px);
    if (drag.current === "base") onBase(Math.round(f));
    else onFrame(f);
  };
  const labels: number[] = [];
  let lastX = -Infinity;
  snaps.forEach((s, i) => {
    const px = x(i);
    if (px - lastX > 96 && px < width - 50) { labels.push(s.taken_at); lastX = px; }
  });

  const key = (which: "base" | "frame") => (e: React.KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, Home: -n, End: n }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    const next = Math.min(n - 1, Math.max(0, (which === "base" ? base : Math.round(frame)) + step));
    if (which === "base") onBase(next); else onSettle(next);
  };
  const here = Math.round(frame);

  return (
    <div className="timeline">
      <button className="play" onClick={onPlay} disabled={n < 2} aria-label={playing ? t("stop") : t("play")} title={`${playing ? t("stop") : t("play")} (Space)`}>
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          {playing ? <path d="M3 3h10v10H3z" fill="currentColor" /> : <path d="M4 2.5v11l9.5-5.5z" fill="currentColor" />}
        </svg>
      </button>
      <div
        ref={box}
        className="track"
        role="group"
        aria-label={t("timelineLabel")}
        onPointerDown={(e) => {
          if (n < 2) return;
          const px = e.clientX - box.current!.getBoundingClientRect().left;
          const near = Math.abs(px - x(base)) < 9 && Math.abs(px - x(base)) < Math.abs(px - x(frame));
          drag.current = near ? "base" : "frame";
          e.currentTarget.setPointerCapture(e.pointerId);
          move(e);
        }}
        onPointerMove={(e) => drag.current && move(e)}
        onPointerUp={(e) => {
          if (drag.current === "frame") {
            const px = e.clientX - box.current!.getBoundingClientRect().left;
            onSettle(Math.round(frameAt(px)));
          }
          drag.current = null;
        }}
        onPointerCancel={() => { if (drag.current === "frame") onSettle(Math.round(frame)); drag.current = null; }}
      >
        <svg width={width} height={HEIGHT} aria-hidden="true">
          <defs>
            <clipPath id="above"><rect x="0" y="0" width={width} height={Math.max(0, level)} /></clipPath>
            <clipPath id="below"><rect x="0" y={level} width={width} height={Math.max(0, HEIGHT - level)} /></clipPath>
          </defs>
          <line className="axis" x1={PAD.left} x2={width - PAD.right} y1={HEIGHT - PAD.bottom + 4} y2={HEIGHT - PAD.bottom + 4} />
          <polygon className="gain" points={area} clipPath="url(#above)" />
          <polygon className="loss" points={area} clipPath="url(#below)" />
          <line className="level" x1={x(f0)} x2={x(f1)} y1={level} y2={level} />
          {n > 1 && <polyline className="curve" points={line} />}
          {snaps.map((s, i) => (
            <g key={s.id}>
              <line className="tick" x1={x(i)} x2={x(i)} y1={HEIGHT - PAD.bottom + 4} y2={HEIGHT - PAD.bottom + (s.note ? 11 : 8)} />
              {s.note && <circle className="noted" cx={x(i)} cy={y(values[i])} r="3" />}
            </g>
          ))}
          {labels.map((at) => <text key={at} x={xt(at)} y={HEIGHT - 4} textAnchor={xt(at) < 40 ? "start" : "middle"}>{date(at)}</text>)}
        </svg>
        {n > 1 && (
          <span
            className="handle base" style={{ left: x(base) }} tabIndex={0} role="slider" aria-label={t("baseline")}
            aria-valuemin={0} aria-valuemax={n - 1} aria-valuenow={base}
            aria-valuetext={`${date(snaps[base].taken_at, true)}, ${bytes(values[base])}`} onKeyDown={key("base")}
          />
        )}
        <span
          className="handle now" style={{ left: x(frame) }} tabIndex={0} role="slider" aria-label={t("viewing")}
          aria-valuemin={0} aria-valuemax={n - 1} aria-valuenow={here}
          aria-valuetext={`${date(snaps[here].taken_at, true)}, ${bytes(values[here])}, ${signed(values[here] - values[base])}`}
          onKeyDown={key("frame")}
        >
          <i style={{ top: y(value(frame)) }} />
          <em className={x(frame) > width - 170 ? "flip" : ""}>
            {date(time(frame), n < 2 || t1 - t0 < 3 * 86400)}
            {snaps[here].note && Math.abs(frame - here) < 0.02 ? ` · ${snaps[here].note}` : ""}
          </em>
        </span>
      </div>
    </div>
  );
}
