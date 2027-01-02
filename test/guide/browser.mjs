// A hidden Chrome of its own, for taking pictures. Set CHROME if it is not in the usual place.
import { spawn } from "node:child_process"; import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"; import { tmpdir } from "node:os"; import { join } from "node:path";
export async function browser({ w = 1440, h = 900, dpr = 1, mobile = false } = {}) {
  // Chrome picks a free port by itself and writes it down. Two tests that guessed the same one would share a browser, or wait for ever.
  const dir = mkdtempSync(join(tmpdir(), "counterpart-chrome-"));
  const p = spawn(process.env.CHROME ?? ["C:/Program Files/Google/Chrome/Application/chrome.exe", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"].find(existsSync) ?? "google-chrome", ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${dir}`, "--no-first-run", "--hide-scrollbars", "--mute-audio", "--allow-file-access-from-files", "about:blank"], { stdio: "ignore" });
  let t; for (const until = Date.now() + 30_000; Date.now() < until && !t;) { await new Promise((r) => setTimeout(r, 200)); let port; try { port = readFileSync(join(dir, "DevToolsActivePort"), "utf8").split("\n")[0]; } catch { continue; } t = (await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(3000) }).then((r) => r.json()).catch(() => [])).find((x) => x.type === "page"); }
  if (!t) { p.kill(); throw new Error("Chrome did not start within 30 seconds."); }
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r, no) => { const late = setTimeout(() => no(new Error("Chrome did not open a connection.")), 15_000); ws.onopen = () => { clearTimeout(late); r(); }; ws.onerror = () => { clearTimeout(late); p.kill(); no(new Error("Chrome refused the connection.")); }; }); let id = 0; const wait = new Map(), logs = [];
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id) { wait.get(d.id)?.(d.result ?? d); wait.delete(d.id); } else if (d.method === "Runtime.exceptionThrown") logs.push("ERR " + (d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text)); else if (d.method === "Runtime.consoleAPICalled") logs.push(d.params.type + " " + d.params.args.map((a) => a.value ?? a.description).join(" ")); else if (d.method === "Log.entryAdded") logs.push(d.params.entry.level + " " + d.params.entry.text + " " + (d.params.entry.url ?? "")); };
  // Without a limit, one lost answer would hold the caller for ever, and nobody would know what it waited for.
  const cmd = (method, params = {}) => new Promise((ok, no) => { const n = ++id, t = setTimeout(() => { wait.delete(n); no(new Error(`Chrome did not answer ${method} ${JSON.stringify(params).slice(0, 160)}`)); }, 30_000); wait.set(n, (v) => { clearTimeout(t); ok(v); }); ws.send(JSON.stringify({ id: n, method, params })); });
  // Chrome may be gone before it answers "Browser.close".
  ws.onclose = () => { for (const done of wait.values()) done({}); wait.clear(); };
  await cmd("Runtime.enable"); await cmd("Page.enable"); await cmd("Log.enable"); await cmd("Network.enable");
  const b = { cmd, logs, sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
    size: (w, h, dpr = 1, mobile = false) => cmd("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: dpr, mobile }),
    go: async (u, ms = 1500) => { await cmd("Page.navigate", { url: u }); await b.sleep(ms); },
    js: async (e) => { const r = await cmd("Runtime.evaluate", { expression: e, awaitPromise: true, returnByValue: true }); return r.exceptionDetails ? "ERR " + r.exceptionDetails.exception?.description : r.result?.value; },
    shot: async (f, o = {}) => writeFileSync(f, Buffer.from((await cmd("Page.captureScreenshot", { format: "png", ...o })).data, "base64")),
    move: (x, y) => cmd("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }), click: async (x, y) => { for (const type of ["mousePressed", "mouseReleased"]) await cmd("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 }); }, type: (text) => cmd("Input.insertText", { text }),
    end: async () => { await cmd("Browser.close").catch(() => {}); if (p.exitCode === null && p.signalCode === null) { const gone = new Promise((r) => p.once("exit", r)); p.kill(); await Promise.race([gone, b.sleep(5000)]); } await b.sleep(500); try { rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } catch { /* A helper of Chrome still holds a file. The folder is a temporary one, and no reason to fail a test. */ } } };
  await b.size(w, h, dpr, mobile); return b;
}
