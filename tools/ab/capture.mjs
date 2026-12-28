#!/usr/bin/env node
// Headless Chrome CDP driver for the A/B reference.
//
//   node capture.mjs --out DIR --times 1560,4200 [--reset-each]
//   node capture.mjs --out DIR --fps 120 --from 11000 --to 13000
//
// Launching Chrome: set CHROME to a Chrome/Chromium/chrome-headless-shell binary,
// otherwise common names and /tmp/chrome are probed. Needs the DevTools protocol
// over Node's built-in WebSocket (Node >= 22).
import { spawn } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

function parseArgs(argv) {
  const args = { width: 760, height: 440, resetEach: false, fps: 0 };
  for (let i = 2; i < argv.length; i++) {
    const a = argv[i];
    const next = () => argv[++i];
    if (a === "--out") args.out = next();
    else if (a === "--times") args.times = next().split(",").map(Number);
    else if (a === "--fps") args.fps = Number(next());
    else if (a === "--from") args.from = Number(next());
    else if (a === "--to") args.to = Number(next());
    else if (a === "--width") args.width = Number(next());
    else if (a === "--height") args.height = Number(next());
    else if (a === "--url") args.url = next();
    else if (a === "--reset-each") args.resetEach = true;
    else throw new Error(`unknown argument ${a}`);
  }
  if (!args.out) throw new Error("--out is required");
  if (!args.times && !(args.fps > 0)) throw new Error("--times or --fps/--from/--to required");
  return args;
}

function findChrome() {
  const candidates = [
    process.env.CHROME,
    "/tmp/chrome/chrome-headless-shell-linux64/chrome-headless-shell",
    "chrome-headless-shell",
    "google-chrome",
    "chromium",
    "chromium-browser",
  ].filter(Boolean);
  for (const c of candidates) {
    if (c.includes("/")) {
      if (existsSync(c)) return c;
    } else {
      const found = spawnSyncLookup(c);
      if (found) return found;
    }
  }
  throw new Error("Chrome not found; set CHROME=/path/to/chrome-headless-shell");
}

function spawnSyncLookup(name) {
  const paths = (process.env.PATH || "").split(":");
  for (const p of paths) {
    const full = join(p, name);
    if (existsSync(full)) return full;
  }
  return null;
}

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.nextId = 1;
    this.pending = new Map();
    this.events = [];
    ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(`${msg.error.message} ${JSON.stringify(msg.error.data || "")}`));
        else resolve(msg.result);
      } else if (msg.method) {
        this.events.push(msg);
      }
    });
  }
  send(method, params = {}, sessionId) {
    const id = this.nextId++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify(payload));
    });
  }
}

async function launch() {
  const bin = findChrome();
  const profile = mkdtempSync(join(tmpdir(), "overlayrics-ab-"));
  const proc = spawn(
    bin,
    [
      "--headless",
      "--no-sandbox",
      "--disable-gpu",
      "--hide-scrollbars",
      "--force-device-scale-factor=1",
      "--font-render-hinting=none",
      "--disable-lcd-text",
      "--allow-file-access-from-files",
      "--remote-debugging-port=0",
      `--user-data-dir=${profile}`,
      "about:blank",
    ],
    { stdio: ["ignore", "pipe", "pipe"] },
  );
  let wsUrl = await new Promise((resolve, reject) => {
    let buf = "";
    const timer = setTimeout(() => reject(new Error(`Chrome did not report a DevTools endpoint:\n${buf}`)), 15000);
    const onData = (chunk) => {
      buf += chunk.toString();
      const m = buf.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m) {
        clearTimeout(timer);
        resolve(m[1]);
      }
    };
    proc.stderr.on("data", onData);
    proc.stdout.on("data", onData);
    proc.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`Chrome exited early (${code}):\n${buf}`));
    });
  });
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve);
    ws.addEventListener("error", reject);
  });
  const cdp = new Cdp(ws);
  return { proc, cdp };
}

async function openSession(cdp, args, pageUrl) {
  const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
  await cdp.send("Page.enable", {}, sessionId);
  await cdp.send("Runtime.enable", {}, sessionId);
  await cdp.send(
    "Emulation.setDeviceMetricsOverride",
    { width: args.width, height: args.height, deviceScaleFactor: 1, mobile: false },
    sessionId,
  );
  await cdp.send(
    "Emulation.setDefaultBackgroundColorOverride",
    { color: { r: 0, g: 0, b: 0, a: 0 } },
    sessionId,
  );
  await cdp.send("Page.navigate", { url: pageUrl }, sessionId);
  const deadline = Date.now() + 20000;
  for (;;) {
    const res = await cdp.send(
      "Runtime.evaluate",
      {
        expression: `JSON.stringify({ready: window.__ready === true, error: window.__error || null})`,
        returnByValue: true,
      },
      sessionId,
    );
    const state = JSON.parse(res.result.value || "{}");
    if (state.error) throw new Error(`reference page error: ${state.error}`);
    if (state.ready) break;
    if (Date.now() > deadline) throw new Error("reference page did not become ready");
    await new Promise((r) => setTimeout(r, 50));
  }
  await cdp.send(
    "Runtime.evaluate",
    { expression: `document.fonts.ready.then(() => true)`, awaitPromise: true, returnByValue: true },
    sessionId,
  );
  return { targetId, sessionId };
}

async function renderAndShoot(cdp, sessionId, tMs, outPath, instant = true) {
  const res = await cdp.send(
    "Runtime.evaluate",
    {
      expression: `window.__renderAt(${Number(tMs)}, {instant: ${instant ? "true" : "false"}})`,
      awaitPromise: true,
      returnByValue: true,
    },
    sessionId,
  );
  if (res.exceptionDetails) {
    throw new Error(`render failed at ${tMs}: ${JSON.stringify(res.exceptionDetails)}`);
  }
  const shot = await cdp.send(
    "Page.captureScreenshot",
    { format: "png", captureBeyondViewport: false, fromSurface: true },
    sessionId,
  );
  writeFileSync(outPath, Buffer.from(shot.data, "base64"));
  return res.result.value;
}

const args = parseArgs(process.argv);
const pageUrl = args.url ? args.url : `${pathToFileURL(join(here, "reference.html")).href}`;
mkdirSync(args.out, { recursive: true });
const { proc, cdp } = await launch();
let exitCode = 0;
try {
  if (args.times) {
    if (args.resetEach) {
      for (const t of args.times) {
        const { sessionId, targetId } = await openSession(cdp, args, pageUrl);
        const info = await renderAndShoot(cdp, sessionId, t, join(args.out, `ref_${t}.png`));
        console.log(`ref ${t} ms`, JSON.stringify(info));
        await cdp.send("Target.closeTarget", { targetId });
      }
    } else {
      const { sessionId, targetId } = await openSession(cdp, args, pageUrl);
      for (const t of args.times) {
        const info = await renderAndShoot(cdp, sessionId, t, join(args.out, `ref_${t}.png`));
        console.log(`ref ${t} ms`, JSON.stringify(info));
      }
      await cdp.send("Target.closeTarget", { targetId });
    }
  }
  if (args.fps > 0) {
    const { sessionId, targetId } = await openSession(cdp, args, pageUrl);
    // __renderAt resets and replays the scripted clock from 0 on its own
    // (same 20 ms-step history as `overlayrics render --sequence`).
    const count = Math.round(((args.to - args.from) / 1000) * args.fps) + 1;
    for (let i = 0; i < count; i++) {
      // Same integer-millisecond rounding as the Rust sequence renderer.
      const t = Math.round(args.from + (i * 1000) / args.fps);
      const out = join(args.out, `ref_${String(i).padStart(4, "0")}.png`);
      await renderAndShoot(cdp, sessionId, t, out, false);
      if (i % 30 === 0) console.log(`ref frame ${i}/${count} t=${t}`);
    }
    await cdp.send("Target.closeTarget", { targetId });
  }
} catch (err) {
  console.error(err);
  exitCode = 1;
} finally {
  try {
    cdp.ws.close();
  } catch {}
  proc.kill("SIGKILL");
  await new Promise((r) => setTimeout(r, 200));
  process.exit(exitCode);
}
