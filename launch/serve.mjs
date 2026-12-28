// Filming only: the built interface and the real engine (the repo's own bridge example),
// on one local port, with a throwaway history that holds nothing but the sample disk.
// The interface is served untouched; /rpc is passed through to the engine.
import { spawn } from "node:child_process";
import { createServer, request } from "node:http";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";

const dist = "apps/desktop/dist";
const engine = spawn("target/release/examples/bridge", [], {
  env: { PATH: process.env.PATH, HOME: "/home/sam", AFTERDISK_DATA: mkdtempSync(join(tmpdir(), "afterdisk-film-")) },
  stdio: ["ignore", "pipe", "inherit"],
});
const stop = () => { engine.kill(); process.exit(0); };
process.on("SIGTERM", stop);
process.on("SIGINT", stop);
process.on("exit", () => engine.kill());
await new Promise((ok, no) => { engine.stdout.once("data", ok); engine.once("exit", () => no(new Error("engine stopped"))); });

const rpc = async (name, args = {}) => {
  const r = await fetch(`http://127.0.0.1:4877/rpc/${name}`, { method: "POST", headers: { "x-afterdisk": "1" }, body: JSON.stringify(args) });
  if (!r.ok) throw new Error(`${name}: ${await r.text()}`);
  return r.json();
};
await rpc("install_demo");
const { settings } = await rpc("overview");
await rpc("save_settings", { ...settings, theme: process.env.THEME ?? "dark", language: "en" });

const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
createServer((q, s) => {
  if (q.url.startsWith("/rpc/")) {
    const p = request({ host: "127.0.0.1", port: 4877, path: q.url, method: q.method, headers: q.headers }, (r) => { s.writeHead(r.statusCode, r.headers); r.pipe(s); });
    p.on("error", () => s.writeHead(502).end());
    return void q.pipe(p);
  }
  const path = normalize(new URL(q.url, "http://x").pathname);
  const file = join(dist, path === "/" ? "index.html" : path);
  if (!existsSync(file)) return void s.writeHead(204).end();
  s.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" }).end(readFileSync(file));
}).listen(Number(process.env.PORT), "127.0.0.1");
