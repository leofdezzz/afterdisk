import { useEffect, useMemo, useRef, useState } from "react";
import type { Film } from "./api.ts";
import { bytes, date, signed, t } from "./i18n.ts";
import { capacity, hit, layout, measure, pathOf, plan, weights, type Plan, type Rects } from "./treemap.ts";

export type ColorMode = "change" | "age";

interface Props {
  film: Film;
  /** Fractional capture index being viewed. */
  frame: number;
  base: number;
  mode: ColorMode;
  place: string;
  selected: string | null;
  onSelect(path: string | null): void;
  onZoom(path: string): void;
}

interface Palette { ink: string; dim: string; ground: string; tiles: string[]; tile: string; add: string; free: string; line: string }

function readPalette(el: Element): Palette {
  // Canvas does not understand var() or light-dark(): let CSS resolve them.
  const probe = el.parentElement!.appendChild(document.createElement("i"));
  const v = (n: string) => {
    probe.style.color = `var(${n})`;
    return getComputedStyle(probe).color;
  };
  const out = {
    ink: v("--ink"), dim: v("--dim"), ground: v("--ground"), line: v("--focus"),
    tiles: [v("--ground"), v("--frame-1"), v("--frame-2"), v("--frame-3")],
    tile: v("--tile"), add: v("--add-fill"), free: v("--free"),
  };
  probe.remove();
  return out;
}

function hatch(color: string, scale: number): CanvasPattern | null {
  const c = document.createElement("canvas");
  const s = Math.round(6 * scale);
  c.width = c.height = s;
  const g = c.getContext("2d")!;
  g.strokeStyle = color;
  g.lineWidth = 1.4 * scale;
  g.beginPath();
  for (const o of [-s, 0, s]) { g.moveTo(o - 1, s + 1); g.lineTo(o + s + 1, -1); }
  g.stroke();
  const p = g.createPattern(c, "repeat");
  p?.setTransform(new DOMMatrix().scale(1 / scale));
  return p;
}

const YEAR = 365 * 86400;
const FONT = '"Schibsted Grotesk Variable", system-ui, sans-serif';

export function DiskMap(props: Props) {
  const { film, frame, base, mode, place, selected, onSelect, onZoom } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [theme, setTheme] = useState(0);
  const [hover, setHover] = useState<{ item: number; x: number; y: number } | null>(null);
  const rects = useRef<Rects | null>(null);
  const origin = useRef<{ x: number; y: number; w: number; h: number } | null>(null);
  const entrance = useRef(1);
  const labels = useRef(new Map<string, string>());

  useEffect(() => {
    const el = canvas.current!;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    const repaint = () => setTheme((n) => n + 1);
    const mo = new MutationObserver(repaint);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", repaint);
    void document.fonts.ready.then(repaint);
    return () => { ro.disconnect(); mo.disconnect(); mq.removeEventListener("change", repaint); };
  }, []);

  const p: Plan | null = useMemo(
    () => (size.w && size.h ? plan(film, size.w, size.h) : null),
    [film, size.w, size.h],
  );
  const full = useMemo(() => (p ? capacity(p, base) : 1), [p, base]);
  const colors = useMemo(() => {
    if (!canvas.current) return null;
    const c = readPalette(canvas.current);
    labels.current.clear();
    return { ...c, hatch: hatch(c.free, devicePixelRatio) };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [theme, size.w > 0]);

  const draw = useRef(() => {});
  draw.current = () => {
    const el = canvas.current;
    if (!el || !p || !colors) return;
    const dpr = devicePixelRatio;
    const [W, H] = [size.w, size.h];
    if (el.width !== Math.round(W * dpr) || el.height !== Math.round(H * dpr)) {
      el.width = Math.round(W * dpr);
      el.height = Math.round(H * dpr);
    }
    const g = el.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.fillStyle = colors.ground;
    g.fillRect(0, 0, W, H);

    const w = weights(p, frame, base);
    // Zooming grows the map out of the tile that was opened.
    const k = 1 - (1 - entrance.current) ** 3;
    const o = origin.current;
    const from = o && k < 1 ? o : { x: 0, y: 0, w: W, h: H };
    const mix = (a: number, b: number) => a + (b - a) * k;
    const r = layout(p, w, mix(from.x, 0), mix(from.y, 0), mix(from.w, W) * (w[p.root] / full), mix(from.h, H));
    rects.current = r;
    const now = film.times[film.times.length - 1];

    const text = (s: string, x: number, y: number, max: number, weight: number, color: string) => {
      if (max < 16) return;
      g.font = `${weight} 12px ${FONT}`;
      const key = `${weight}|${Math.floor(max / 3)}|${s}`;
      let fit = labels.current.get(key);
      if (fit === undefined) {
        const limit = Math.floor(max / 3) * 3;
        fit = s;
        if (g.measureText(s).width > limit) {
          let lo = 0, hi = s.length;
          while (lo < hi) {
            const mid = (lo + hi + 1) >> 1;
            if (g.measureText(s.slice(0, mid) + "…").width <= limit) lo = mid; else hi = mid - 1;
          }
          fit = lo > 1 ? s.slice(0, lo) + "…" : "";
        }
        if (labels.current.size > 8000) labels.current.clear();
        labels.current.set(key, fit);
      }
      if (fit) { g.fillStyle = color; g.fillText(fit, x, y); }
    };
    g.textBaseline = "alphabetic";

    // The map is as wide as the largest total in history; say what the gap is.
    const gap = W - r.w[p.root];
    if (k === 1 && gap > 90) text(t("belowPeak", { size: bytes(full - w[p.root]) }), r.w[p.root] + 10, 14, gap - 14, 400, colors.dim);

    let outline = -1;
    for (let i = 0; i < p.items.length; i++) {
      const it = p.items[i];
      const [x, y, rw, rh] = [r.x[i], r.y[i], r.w[i], r.h[i]];
      if (rw < 0.6 || rh < 0.6) continue;
      if (selected !== null && !it.rest && pathOf(film, it.node) === selected) outline = i;
      if (it.inside) {
        if (it.depth === 0) continue;
        g.fillStyle = colors.tiles[Math.min(it.depth, 3)];
        g.fillRect(x, y, rw - 1, rh - 1);
        if (r.header[i] > 13) {
          const total = bytes(measure(p, i, frame, base)[0]);
          g.font = `400 12px ${FONT}`;
          const tw = rw > 130 ? g.measureText(total).width : 0;
          text(it.label, x + 5, y + 14, rw - 14 - tw - (tw ? 8 : 0), 600, colors.ink);
          if (tw) { g.fillStyle = colors.dim; g.font = `400 12px ${FONT}`; g.fillText(total, x + rw - tw - 6, y + 14); }
        }
        continue;
      }
      const [cur, old] = measure(p, i, frame, base);
      const area = Math.max(cur, old);
      if (area <= 0) continue;
      const tw = Math.max(0.5, rw - 1);
      const th = Math.max(0.5, rh - 1);
      if (mode === "age" && !it.rest) {
        const age = Math.min(1, Math.max(0, now - film.nodes[it.node].mtime) / YEAR);
        g.fillStyle = colors.tile;
        g.fillRect(x, y, tw, th);
        g.globalAlpha = 0.42 * (1 - Math.sqrt(age));
        g.fillStyle = colors.ink;
        g.fillRect(x, y, tw, th);
        g.globalAlpha = 1;
      } else {
        const kept = mode === "age" ? 1 : Math.min(cur, old) / area;
        g.globalAlpha = it.rest ? 0.55 : 1;
        // Unchanged bytes first, then what was added or freed.
        const [kw, kh] = it.fill === 0 ? [tw * kept, th] : [tw, th * kept];
        g.fillStyle = colors.tile;
        g.fillRect(x, y, kw, kh);
        if (kept < 0.999) {
          const lost = cur < old;
          const box: [number, number, number, number] =
            it.fill === 0 ? [x + kw, y, tw - kw, th] : [x, y + kh, tw, th - kh];
          if (lost) {
            g.fillStyle = colors.tiles[Math.min(it.depth, 3)];
            g.fillRect(...box);
            g.fillStyle = colors.hatch ?? colors.free;
          } else {
            g.fillStyle = colors.add;
          }
          g.fillRect(...box);
        }
        g.globalAlpha = 1;
      }
      if (rw > 40 && rh > 19 && !it.rest) {
        const ghost = mode === "change" && cur < old * 0.4;
        if (ghost) {
          // Text over hatching needs a plate to stay legible.
          g.font = `500 12px ${FONT}`;
          g.fillStyle = colors.tiles[Math.min(it.depth, 3)];
          g.fillRect(x + 2, y + 2, Math.min(rw - 5, g.measureText(it.label).width + 6), 16);
        }
        text(it.label, x + 5, y + 14, rw - 11, 500, ghost ? colors.dim : colors.ink);
        if (rh > 36 && rw > 56) text(bytes(cur), x + 5, y + 29, rw - 11, 400, ghost ? colors.dim : colors.ink);
      }
    }
    for (const [i, width] of [[outline, 2.5], [hover?.item ?? -1, 1.5]] as const) {
      if (i <= 0 || i >= p.items.length) continue;
      g.strokeStyle = colors.line;
      g.lineWidth = width;
      g.strokeRect(r.x[i] + width / 2, r.y[i] + width / 2, Math.max(0, r.w[i] - 1 - width), Math.max(0, r.h[i] - 1 - width));
    }
  };

  useEffect(() => draw.current());

  // Entrance animation when a different folder is shown.
  const shown = useRef(film.path);
  useEffect(() => {
    setHover(null);
    if (shown.current === film.path) return;
    const deeper = film.path.startsWith(shown.current);
    shown.current = film.path;
    if (!deeper) origin.current = null;
    if (!origin.current || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const start = performance.now();
    let raf = 0;
    const step = (now: number) => {
      entrance.current = Math.min(1, (now - start) / 260);
      draw.current();
      if (entrance.current < 1) raf = requestAnimationFrame(step);
    };
    entrance.current = 0;
    draw.current();
    raf = requestAnimationFrame(step);
    return () => { cancelAnimationFrame(raf); entrance.current = 1; };
  }, [film]);

  const at = (e: React.MouseEvent) => {
    const b = canvas.current!.getBoundingClientRect();
    const [x, y] = [e.clientX - b.left, e.clientY - b.top];
    return { x, y, item: p && rects.current ? hit(p, rects.current, x, y) : -1 };
  };
  const zoomTarget = (item: number): number => {
    // A file opens the folder around it.
    let node = p!.items[item].node;
    if (!film.nodes[node].dir) node = film.nodes[node].parent;
    return node;
  };

  const tip = hover && p && hover.item > 0 ? p.items[hover.item] : null;
  const [tipNow, tipOld] = tip ? measure(p!, hover!.item, frame, base) : [0, 0];

  return (
    <div className="map">
      <canvas
        ref={canvas}
        role="img"
        aria-label={t("mapLabel", { place })}
        onMouseMove={(e) => { const h = at(e); setHover(h.item > 0 ? h : null); }}
        onMouseLeave={() => setHover(null)}
        onClick={(e) => {
          const h = at(e);
          onSelect(h.item > 0 ? pathOf(film, p!.items[h.item].node) : null);
        }}
        onDoubleClick={(e) => {
          const h = at(e);
          if (h.item <= 0) return;
          const node = zoomTarget(h.item);
          if (node === 0) return;
          const i = p!.items.findIndex((x) => x.node === node && !x.rest);
          const r = rects.current!;
          if (i >= 0) origin.current = { x: r.x[i], y: r.y[i], w: r.w[i], h: r.h[i] };
          onZoom(pathOf(film, node));
        }}
      />
      {tip && (
        <div
          className="tip"
          style={{
            left: Math.min(hover!.x + 14, size.w - 290),
            top: hover!.y > size.h - 130 ? hover!.y - 104 : hover!.y + 16,
          }}
        >
          <strong>{tip.rest ? t("smaller") : film.nodes[tip.node].name}</strong>
          <span className="path">{pathOf(film, tip.node)}</span>
          <span>
            {bytes(tipNow)}
            {tipNow !== tipOld && <b className={tipNow > tipOld ? "add" : "free"}> {signed(tipNow - tipOld)}</b>}
          </span>
          {!tip.rest && film.times.length > 2 && <Spark sizes={film.nodes[tip.node].sizes} frame={frame} />}
          {mode === "age" && !tip.rest && <span className="path">{date(film.nodes[tip.node].mtime)}</span>}
        </div>
      )}
    </div>
  );
}

function Spark({ sizes, frame }: { sizes: number[]; frame: number }) {
  const max = Math.max(1, ...sizes);
  const x = (i: number) => (i / (sizes.length - 1)) * 200;
  const y = (v: number) => 26 - (Math.max(0, v) / max) * 24;
  return (
    <svg width="200" height="28" aria-hidden="true">
      <polyline points={sizes.map((s, i) => `${x(i)},${y(s)}`).join(" ")} fill="none" stroke="currentColor" strokeWidth="1.5" />
      <line x1={x(frame)} x2={x(frame)} y1="0" y2="28" stroke="currentColor" strokeOpacity="0.4" />
    </svg>
  );
}
