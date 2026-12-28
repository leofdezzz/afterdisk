import assert from "node:assert/strict";
import { test } from "node:test";
import type { Film } from "./api.ts";
import { capacity, hit, layout, pathOf, plan, weights } from "./treemap.ts";

const G = 1e9;
const node = (name: string, parent: number, dir: boolean, ...sizes: number[]) => ({ name, parent, dir, sizes, mtime: 0 });
const film: Film = {
  path: "", times: [0, 1, 2], ids: [1, 2, 3], threshold: 1,
  nodes: [
    node("", 0, true, 10 * G, 16 * G, 9 * G),
    node("home", 0, true, 6 * G, 12 * G, 5 * G),
    node("a", 1, false, 4 * G, 4 * G, 4 * G),
    node("b", 1, false, -1, 7 * G, -1),
    node("var", 0, false, 3 * G, 3 * G, 3 * G),
  ],
};
const W = 900, H = 600;

test("tile area is proportional to max(now, baseline)", () => {
  const p = plan(film, W, H);
  // home at frame 1: a (4) + b (7) + untracked rest, which shrank from 2 to 1 and keeps its footprint.
  const w = weights(p, 1, 0);
  const r = layout(p, w, 0, 0, W, H);
  const area = (name: string) => {
    const i = p.items.findIndex((x) => !x.rest && x.label === name);
    return r.w[i] * r.h[i];
  };
  assert.ok(Math.abs(area("home") / area("var") - 13 / 3) < 0.01);
});

test("removed items keep their place as ghosts", () => {
  const p = plan(film, W, H);
  const b = p.items.findIndex((x) => x.label === "b");
  assert.equal(weights(p, 2, 1)[b], 7 * G);
  assert.equal(weights(p, 2, 0)[b], 0);
  assert.ok(capacity(p, 1) >= 16 * G);
});

test("layout is continuous in time and stays inside its parent", () => {
  const p = plan(film, W, H);
  let last = layout(p, weights(p, 0, 0), 0, 0, W, H);
  for (let f = 0.01; f <= 2; f += 0.01) {
    const r = layout(p, weights(p, f, 0), 0, 0, W, H);
    p.items.forEach((it, i) => {
      assert.ok(Math.abs(r.x[i] - last.x[i]) < 25 && Math.abs(r.w[i] - last.w[i]) < 25, `jump at ${f}`);
      for (const k of it.kids) {
        assert.ok(r.x[k] >= r.x[i] - 0.01 && r.x[k] + r.w[k] <= r.x[i] + r.w[i] + 0.01);
        assert.ok(r.y[k] >= r.y[i] - 0.01 && r.y[k] + r.h[k] <= r.y[i] + r.h[i] + 0.01);
      }
    });
    last = r;
  }
});

test("hit testing finds the deepest tile", () => {
  const p = plan(film, W, H);
  const r = layout(p, weights(p, 1, 0), 0, 0, W, H);
  const b = p.items.findIndex((x) => x.label === "b");
  const found = hit(p, r, r.x[b] + r.w[b] / 2, r.y[b] + r.h[b] / 2);
  assert.equal(found, b);
  assert.equal(pathOf(film, p.items[found].node), "home/b");
  assert.equal(hit(p, r, -5, 5), -1);
});
