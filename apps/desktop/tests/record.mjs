// Records the README animation from the sample disk. Needs the bridge and `pnpm dev`.
// node tests/record.mjs <output folder>
import { chromium } from "@playwright/test";

const out = process.argv[2];
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ viewport: { width: 1200, height: 740 }, colorScheme: "dark", locale: "en-US" });
await page.goto("http://localhost:5177");
const welcome = page.getByRole("button", { name: "Explore a sample disk" });
await welcome.or(page.locator(".causes")).first().waitFor();
if (await welcome.isVisible()) await welcome.click();
await page.locator(".causes li").first().waitFor();
await page.locator(".handle.now").focus();
await page.keyboard.press("Home");
// Step frame by frame so the recording does not depend on machine speed.
await page.evaluate(() => {
  let now = 0;
  const queue = [];
  window.requestAnimationFrame = (f) => queue.push(f);
  window.advance = (ms) => { now += ms; queue.splice(0).forEach((f) => f(now)); };
});
await page.locator(".play").click();
await page.mouse.move(5, 5);
const fps = 15;
for (let i = 0; i < fps * 11; i++) {
  await page.evaluate((ms) => window.advance(ms), 1000 / fps);
  await page.screenshot({ path: `${out}/${String(i).padStart(4, "0")}.png` });
}
await browser.close();
