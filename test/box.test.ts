import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { openBox } from "../src/client/box.ts";
import { run } from "../src/client/run.ts";
import { runContract } from "../src/client/verify.ts";

// The locked box exists only on Linux with bubblewrap. Elsewhere this says "skipped", never "passed".
const skip = process.platform !== "linux" ? "the locked box needs Linux" : openBox("auto").on ? false : openBox("auto").why;
let dir: string, copy: string, other: string, secret: string;
before(() => {
  if (skip) return;
  dir = realpathSync(mkdtempSync(join(tmpdir(), "counterpart-box-"))); copy = join(dir, "copy"); other = join(dir, "other");
  mkdirSync(copy); mkdirSync(join(other, "node_modules", "dep"), { recursive: true });
  writeFileSync(join(other, "private.txt"), "another project"); writeFileSync(join(other, "node_modules/dep/index.js"), "module.exports = 7;");
  symlinkSync(join(other, "node_modules"), join(copy, "node_modules"));
  secret = join(homedir(), `.counterpart-box-test-${process.pid}`); writeFileSync(secret, "sign-in");
  openBox("required");
});
after(() => { openBox("off"); if (dir) rmSync(dir, { recursive: true, force: true }); if (secret) rmSync(secret, { force: true }); });
const js = (code: string) => run(`node -e '${code}'`, copy);

test("the project's code works normally inside the box", { skip }, async () => {
  writeFileSync(join(copy, "a.test.js"), 'require("node:test")("adds", () => require("node:assert").equal(require("dep"), 7));');
  const r = await run("node --test a.test.js", copy); assert.ok(r.ok, r.output);
  await run("echo made > made.txt", copy); assert.equal(readFileSync(join(copy, "made.txt"), "utf8"), "made\n");
});
test("it cannot read sign-ins or other projects, change the system or borrowed packages, or see other programs", { skip }, async () => {
  const cannot = async (code: string, what: string) => { const r = await js(code); assert.equal(r.ok, false, `${what}: ${r.output}`); };
  await cannot(`require("fs").readFileSync("${secret}")`, "a sign-in in the home folder");
  await cannot(`require("fs").readFileSync("${other}/private.txt")`, "another project");
  await cannot(`require("fs").writeFileSync("${other}/node_modules/dep/index.js", "x")`, "borrowed packages");
  await cannot('require("fs").writeFileSync("/etc/counterpart-box-test", "x")', "the system");
  await cannot(`process.kill(${process.pid}, 0)`, "a program outside");
  await js(`require("fs").writeFileSync("/tmp/counterpart-box-${process.pid}", "x")`); assert.ok(!existsSync(`/tmp/counterpart-box-${process.pid}`), "its temporary files are its own");
  const seen = await js('console.log(require("fs").readdirSync("/proc").filter((p) => +p).length)'); assert.ok(Number(seen.stdout) < 8, seen.output);
});
test("the real app starts in the box and can still be called, and stops completely", { skip }, async () => {
  writeFileSync(join(copy, "server.js"), 'require("http").createServer((q, r) => { r.setHeader("content-type", "application/json"); r.end(JSON.stringify({ ok: true })); }).listen(process.env.PORT, "127.0.0.1");');
  const r = await runContract(copy, { start: "node server.js", url: "http://127.0.0.1:{port}" }, [{ name: "answers", method: "GET", path: "/", expect: { status: 200, json: { ok: true } } } as any]);
  assert.ok(r.ok, r.detail);
  const slow = await run("node -e 'setInterval(() => {}, 1000)'", copy, { timeoutMs: 700 }); assert.ok(slow.timedOut);
  const left = await run(`ps -eo args | grep -c "[s]etInterval(() => {}, 1000)"`, copy, { free: true }); assert.equal(left.stdout.trim(), "0", "nothing keeps running");
});
