import { expect, test, type Page } from "@playwright/test";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const dir = process.env.E2E_DIR!;
const disk = join(dir, "disk");
const shots = process.env.SHOTS;
const shot = async (page: Page, name: string) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

test.describe.configure({ mode: "serial" });

let errors: string[] = [];
test.beforeEach(({ page }) => {
  errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
});
test.afterEach(() => expect(errors).toEqual([]));

async function rpc(page: Page, name: string, args: object) {
  const r = await page.request.post(`/rpc/${name}`, { headers: { "x-afterdisk": "1" }, data: JSON.stringify(args) });
  return r.json();
}

/** Distinct colours on the map: a blank or single-colour canvas is a failure. */
const mapColors = (page: Page) =>
  page.evaluate(() => {
    const c = document.querySelector("canvas")!;
    const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
    const seen = new Set<number>();
    for (let i = 0; i < d.length; i += 4 * 37) seen.add((d[i] << 16) | (d[i + 1] << 8) | d[i + 2]);
    return seen.size;
  });

/** Opens the app on the sample disk, as a returning user would find it. */
async function openSample(page: Page) {
  await page.goto("/");
  const demo = (await rpc(page, "overview", {})).locations.find((l: { demo: boolean }) => l.demo);
  await page.evaluate((id) => localStorage.setItem("location", String(id)), demo.id);
  await page.reload();
  await expect(page.locator(".causes li").first()).toBeVisible();
  return demo;
}

test("first run, capture, change, compare, report, reopen", async ({ page }) => {
  mkdirSync(join(disk, "photos"), { recursive: true });
  writeFileSync(join(disk, "photos/beach.jpg"), Buffer.alloc(3_000_000, 1));
  writeFileSync(join(disk, "photos/old.jpg"), Buffer.alloc(2_000_000, 1));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "See what changed on your computer." })).toBeVisible();
  await shot(page, "welcome");

  page.once("dialog", (d) => d.accept(disk));
  await page.getByRole("button", { name: "Choose a folder…" }).click();
  await expect(page.getByText("First capture saved", { exact: false })).toBeVisible();
  await expect(page.getByText("This is your starting point")).toBeVisible();

  mkdirSync(join(disk, "game"));
  writeFileSync(join(disk, "game/data.pak"), Buffer.alloc(9_000_000, 1));
  rmSync(join(disk, "photos/old.jpg"));
  await page.getByRole("button", { name: "Capture now" }).click();
  await expect(page.getByText("since the previous one", { exact: false })).toBeVisible();
  await expect(page.locator(".figure")).toHaveText(/^\+6\.6\d MiB$/);

  await page.getByRole("tab", { name: "Changes" }).click();
  await expect(page.locator(".rows li")).toHaveCount(2);
  await page.getByRole("searchbox").fill("*.jpg");
  await expect(page.locator(".rows li")).toHaveCount(1);
  await expect(page.locator(".rows li")).toContainText("old.jpg");

  await page.getByRole("button", { name: "Export report" }).click();
  await page.getByLabel("Hide personal names").uncheck();
  const report = join(dir, "report.html");
  page.once("dialog", (d) => d.accept(report));
  await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Report saved.")).toBeVisible();
  expect(readFileSync(report, "utf8")).toContain("game");

  await page.reload();
  await expect(page.locator(".figure")).toHaveText(/^\+6\.6\d MiB$/);
});

test("sample disk: explore, travel in time, zoom", async ({ page }) => {
  await page.goto("/");
  await page.locator(".places .current").click();
  await page.getByRole("button", { name: "Explore a sample disk" }).click();
  await expect(page.getByText("Synthetic sample data", { exact: false })).toBeVisible();
  await expect(page.locator(".causes li").first()).toBeVisible();
  await page.waitForTimeout(300);
  await shot(page, "story-light");
  expect(await mapColors(page)).toBeGreaterThan(20);

  // Time travel by keyboard: the numbers and the list follow.
  const figure = page.locator(".figure");
  const before = await figure.textContent();
  for (let i = 0; i < 8; i++) await page.keyboard.press("ArrowLeft");
  await expect(figure).not.toHaveText(before!);
  await page.keyboard.press("Space");
  await expect(page.getByRole("button", { name: "Stop" })).toBeVisible();
  await page.waitForTimeout(400);
  await page.keyboard.press("Space");

  await page.locator(".handle.now").focus();
  await page.keyboard.press("End");
  await page.locator(".handle.base").focus();
  await page.keyboard.press("Home");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.waitForTimeout(300);
  await shot(page, "story-dark");

  await page.getByRole("tab", { name: "Contents" }).click();
  await page.locator(".rows button", { hasText: "home/" }).dblclick();
  await expect(page.locator(".crumbs")).toContainText("home");
  await page.locator(".rows button", { hasText: "sam/" }).dblclick();
  await expect(page.locator(".crumbs")).toContainText("sam");
  await page.waitForTimeout(500);
  await page.mouse.move(420, 420);
  await expect(page.locator(".tip")).toBeVisible();
  await shot(page, "contents-dark");
  await page.keyboard.press("Backspace");
  await expect(page.locator(".crumbs")).not.toContainText("sam");
});

test("playback stays smooth", async ({ page }) => {
  await openSample(page);
  const fps = await page.evaluate(async () => {
    (document.querySelector(".play") as HTMLButtonElement).click();
    const times: number[] = [];
    await new Promise<void>((done) => {
      const step = (t: number) => { times.push(t); if (times.length < 180) requestAnimationFrame(step); else done(); };
      requestAnimationFrame(step);
    });
    const gaps = times.slice(1).map((t, i) => t - times[i]).sort((a, b) => a - b);
    return { median: 1000 / gaps[gaps.length >> 1], p95ms: gaps[Math.floor(gaps.length * 0.95)] };
  });
  console.log("playback", fps);
  expect(fps.median).toBeGreaterThan(30);
});

test("settings: Spanish, notes, two-step delete, narrow window", async ({ page }) => {
  const demo = await openSample(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByLabel("Language").selectOption("es");
  await expect(page.getByRole("heading", { name: "Ajustes" })).toBeVisible();
  await shot(page, "settings-es");
  await page.getByRole("button", { name: "Eliminar esta captura" }).click();
  await page.getByRole("button", { name: "Eliminar", exact: true }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  expect(await rpc(page, "snapshots", { id: demo.id })).toHaveLength(30);
  await page.setViewportSize({ width: 760, height: 520 });
  await page.waitForTimeout(300);
  await shot(page, "narrow-es");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
