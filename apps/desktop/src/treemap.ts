/**
 * A treemap that can travel through time.
 *
 * Ordinary squarified treemaps reorder tiles whenever sizes change, so nothing can
 * be followed by eye. Here the *topology* (order, nesting, split direction) is
 * decided once from each item's peak size; at any moment only the split positions
 * move. Layout is therefore continuous in time and O(n) per frame.
 *
 * Every tile's area is max(size now, size at the baseline). The part gained since
 * the baseline and the part lost are both drawn to scale: coloured area is bytes.
 */
import type { Film } from "./api.ts";

type Split = { item: number } | { axis: 0 | 1; a: Split; b: Split };

export interface Item {
  /** Film node; for `rest` items, the folder they belong to. */
  node: number;
  /** Everything in the folder too small to have its own tile. */
  rest: boolean;
  label: string;
  depth: number;
  inside: Split | null;
  /** Children, including the rest item. */
  kids: number[];
  /** Direction in which the changed part is stacked. */
  fill: 0 | 1;
}

export interface Plan { film: Film; items: Item[]; root: number; children: number[][] }

const HEADER = 19;

export function sizeAt(film: Film, node: number, frame: number): number {
  const s = film.nodes[node].sizes;
  const i = Math.min(Math.floor(frame), s.length - 1);
  const a = Math.max(0, s[i]);
  const k = frame - i;
  return k <= 0 ? a : a + (Math.max(0, s[i + 1] ?? s[i]) - a) * k;
}

export function plan(film: Film, width: number, height: number): Plan {
  const n = film.nodes.length;
  const children: number[][] = Array.from({ length: n }, () => []);
  for (let i = 1; i < n; i++) children[film.nodes[i].parent].push(i);
  const peak = film.nodes.map((x) => Math.max(0, ...x.sizes));
  const items: Item[] = [];

  const add = (node: number, depth: number, w: number, h: number): number => {
    // Folders that merely wrap one other folder are shown as one: "home/sam".
    let label = film.nodes[node].name;
    while (depth > 0 && children[node].length === 1 && peak[children[node][0]] >= peak[node] * 0.97 && film.nodes[children[node][0]].dir) {
      node = children[node][0];
      label += "/" + film.nodes[node].name;
    }
    const me = items.length;
    const item: Item = { node, rest: false, label, depth, inside: null, kids: [], fill: w > h ? 0 : 1 };
    items.push(item);
    if (children[node].length) {
      const parts = children[node].map((c) => ({ node: c, weight: peak[c] })).sort((a, b) => b.weight - a.weight);
      const rest = Math.max(...film.times.map((_, f) => restOf(film, children, node, f)));
      item.inside = split([...parts, { node: -1, weight: Math.max(rest, 1) }], w, h - (depth ? HEADER : 0), (p, pw, ph) => {
        if (p.node >= 0) {
          const id = add(p.node, depth + 1, pw, ph);
          item.kids.push(id);
          return id;
        }
        items.push({ node, rest: true, label: "", depth: depth + 1, inside: null, kids: [], fill: pw > ph ? 0 : 1 });
        item.kids.push(items.length - 1);
        return items.length - 1;
      });
    }
    return me;
  };
  const root = add(0, 0, width, height);
  return { film, items, root, children };
}

function split<T extends { weight: number }>(parts: T[], w: number, h: number, leaf: (p: T, w: number, h: number) => number): Split {
  if (parts.length === 1) return { item: leaf(parts[0], w, h) };
  const total = parts.reduce((s, p) => s + p.weight, 0);
  let k = 0;
  let sum = 0;
  do sum += parts[k++].weight;
  while (k < parts.length - 1 && sum + parts[k].weight / 2 < total / 2);
  const share = total ? sum / total : 0.5;
  const axis = w >= h ? 0 : 1;
  const [aw, ah, bw, bh] = axis === 0 ? [w * share, h, w * (1 - share), h] : [w, h * share, w, h * (1 - share)];
  return { axis, a: split(parts.slice(0, k), aw, ah, leaf), b: split(parts.slice(k), bw, bh, leaf) };
}

function restOf(film: Film, children: number[][], node: number, frame: number): number {
  let s = sizeAt(film, node, frame);
  for (const c of children[node]) s -= sizeAt(film, c, frame);
  return Math.max(0, s);
}

/** Current and baseline bytes of an item. */
export function measure(p: Plan, item: number, frame: number, base: number): [number, number] {
  const it = p.items[item];
  return it.rest
    ? [restOf(p.film, p.children, it.node, frame), restOf(p.film, p.children, it.node, base)]
    : [sizeAt(p.film, it.node, frame), sizeAt(p.film, it.node, base)];
}

/** Items are created parent first, so a reverse pass adds children up. */
export function weights(p: Plan, frame: number, base: number): Float64Array {
  const w = new Float64Array(p.items.length);
  for (let i = p.items.length - 1; i >= 0; i--) {
    const it = p.items[i];
    if (it.kids.length) for (const k of it.kids) w[i] += w[k];
    else w[i] = Math.max(...measure(p, i, frame, base));
  }
  return w;
}

/** The largest total the map will ever show for this baseline. */
export function capacity(p: Plan, base: number): number {
  return Math.max(1, ...p.film.times.map((_, f) => weights(p, f, base)[p.root]));
}

export interface Rects { x: Float32Array; y: Float32Array; w: Float32Array; h: Float32Array; header: Float32Array }

const ramp = (v: number, from: number, to: number) => Math.min(1, Math.max(0, (v - from) / (to - from)));

export function layout(p: Plan, weight: Float64Array, x: number, y: number, w: number, h: number): Rects {
  const n = p.items.length;
  const r: Rects = {
    x: new Float32Array(n), y: new Float32Array(n), w: new Float32Array(n), h: new Float32Array(n), header: new Float32Array(n),
  };
  const sum = (s: Split): number => ("item" in s ? weight[s.item] : sum(s.a) + sum(s.b));
  const place = (s: Split, x: number, y: number, w: number, h: number): void => {
    if ("item" in s) return put(s.item, x, y, w, h);
    const a = sum(s.a);
    const total = a + sum(s.b);
    const k = total > 0 ? a / total : 0;
    if (s.axis === 0) {
      place(s.a, x, y, w * k, h);
      place(s.b, x + w * k, y, w * (1 - k), h);
    } else {
      place(s.a, x, y, w, h * k);
      place(s.b, x, y + h * k, w, h * (1 - k));
    }
  };
  const put = (i: number, x: number, y: number, w: number, h: number) => {
    r.x[i] = x; r.y[i] = y; r.w[i] = w; r.h[i] = h;
    const it = p.items[i];
    if (!it.inside) return;
    // Headers and padding fade in with size, so nothing jumps during playback.
    const header = it.depth === 0 ? 0 : HEADER * Math.min(ramp(h, 34, 58), ramp(w, 44, 70));
    const pad = it.depth === 0 ? 0 : 2 * ramp(Math.min(w, h), 12, 40);
    r.header[i] = header;
    place(it.inside, x + pad, y + header, Math.max(0, w - pad * 2), Math.max(0, h - header - pad));
  };
  put(p.root, x, y, w, h);
  return r;
}

/** Deepest item under a point. */
export function hit(p: Plan, r: Rects, px: number, py: number): number {
  const inside = (i: number) => px >= r.x[i] && py >= r.y[i] && px < r.x[i] + r.w[i] && py < r.y[i] + r.h[i];
  if (!inside(p.root)) return -1;
  let cur = p.root;
  for (;;) {
    const next = p.items[cur].kids.find(inside);
    if (next === undefined) return cur;
    cur = next;
  }
}

export function pathOf(film: Film, node: number): string {
  const parts: string[] = [];
  for (let i = node; i !== 0; i = film.nodes[i].parent) parts.unshift(film.nodes[i].name);
  if (film.path) parts.unshift(film.path);
  return parts.join("/");
}
