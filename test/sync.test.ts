import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test, type TestContext } from "node:test";
import { pass, world, write } from "./helpers.ts";

const read = (root: string, p: string) => readFileSync(join(root, p), "utf8");
const LINES = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
async function pair(c: TestContext) {
  const w = await world(); c.after(() => w.end());
  const a = await w.person("ann", "web"), b = await w.person("bo", "app");
  write(a.root, { "x.txt": LINES, "gone.txt": "bye\n", ".env": "SECRET=1" });
  const first = await a.ws.publish("first", pass);
  assert.equal(first.status, "published", JSON.stringify(first));
  await b.ws.pull();
  return { w, a, b };
}

test("code arrives, private files stay home", async (c) => {
  const { w, b } = await pair(c);
  assert.equal(read(b.root, "x.txt"), LINES);
  assert.equal(existsSync(join(b.root, ".env")), false);
});
test("edits to different parts merge; deletions travel", async (c) => {
  const { w, a, b } = await pair(c);
  write(a.root, { "x.txt": LINES.replace("one", "ONE") }); rmSync(join(a.root, "gone.txt"));
  await a.ws.publish("top", pass);
  write(b.root, { "x.txt": LINES.replace("seven", "SEVEN") });
  const r = await b.ws.pull();
  assert.deepEqual(r.merged, ["x.txt"]);
  assert.equal(read(b.root, "x.txt"), LINES.replace("one", "ONE").replace("seven", "SEVEN"));
  assert.equal(existsSync(join(b.root, "gone.txt")), false);
  assert.deepEqual(b.ws.dirty(), ["x.txt"]);
});
test("a clash changes nothing at all until a person settles it", async (c) => {
  const { w, a, b } = await pair(c);
  write(a.root, { "x.txt": LINES.replace("two", "ann"), "new.txt": "new" });
  await a.ws.publish("a", pass);
  const mine = LINES.replace("two", "bo"); write(b.root, { "x.txt": mine });
  assert.deepEqual((await b.ws.pull()).conflicts, ["x.txt"]);
  assert.equal(read(b.root, "x.txt"), mine);
  assert.equal(existsSync(join(b.root, "new.txt")), false);
  assert.equal((await b.ws.publish("b", pass)).status, "conflict");
  await b.ws.pull(true);
  assert.match(read(b.root, "x.txt"), /<<<<<<< yours\r?\nbo[\s\S]*ann\r?\n>>>>>>> teammate/);
  assert.equal((await b.ws.publish("b", pass)).status, "blocked");
  write(b.root, { "x.txt": LINES.replace("two", "both") });
  assert.equal((await b.ws.publish("b", pass)).status, "published");
});
test("failing checks and real keys keep work at home", async (c) => {
  const { w, a } = await pair(c);
  write(a.root, { "x.txt": "broken" });
  assert.equal((await a.ws.publish("x", async () => ({ ok: false, checks: "none", detail: "red" }))).status, "checks-failed");
  write(a.root, { "x.txt": `k = "sk-ant-${"b2".repeat(20)}"` });
  assert.equal((await a.ws.publish("x", pass)).status, "blocked");
  assert.equal((await a.browser.get("/me")).projects[0].head, 1);
});
test("only the files that were actually checked are shared", async (c) => {
  const { w, a, b } = await pair(c);
  write(a.root, { "x.txt": "good" });
  const seen: string[] = [];
  await a.ws.publish("x", async () => { seen.push(read(a.root, "x.txt")); if (seen.length === 1) writeFileSync(join(a.root, "x.txt"), "edited during checks"); return pass(); });
  await b.ws.pull();
  assert.deepEqual(seen, ["good", "edited during checks"]);
  assert.equal(read(b.root, "x.txt"), "edited during checks");
});
test("publishing at the same moment keeps both people's work", async (c) => {
  const { w, a, b } = await pair(c);
  write(a.root, { "a.txt": "a" }); write(b.root, { "b.txt": "b" });
  const r = await Promise.all([a.ws.publish("a", pass), b.ws.publish("b", pass)]);
  assert.deepEqual(r.map((x) => x.status), ["published", "published"]);
  const { files } = await a.api.get("changes?from=0");
  assert.ok("a.txt" in files && "b.txt" in files);
});
test("undo restores files but never later edits, then pauses", async (c) => {
  const { w, a, b } = await pair(c);
  write(a.root, { "x.txt": "v2", "y.txt": "v2" }); await a.ws.publish("v2", pass); await b.ws.pull();
  write(b.root, { "y.txt": "bo's later edit" });
  const r = await b.ws.undo();
  assert.deepEqual(r, { restored: ["x.txt"], kept: ["y.txt"] });
  assert.equal(read(b.root, "x.txt"), LINES);
  assert.equal(b.ws.state().paused, true);
});

// ---- problems the lead developer reproduced in version 0.2 ----
test("renaming only the case of a name keeps the file for everyone", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { "ui/Button.js": "b1\n" }); await a.ws.publish("b", pass); await b.ws.pull();
  renameSync(join(a.root, "ui/Button.js"), join(a.root, "ui/button.js"));
  assert.equal((await a.ws.publish("rename", pass)).status, "published");
  await b.ws.pull();
  assert.deepEqual(readdirSync(join(b.root, "ui")), ["button.js"]);
  assert.equal(read(b.root, "ui/button.js"), "b1\n");
  write(b.root, { "z.txt": "z" });
  await b.ws.publish("z", pass); await a.ws.pull();
  assert.deepEqual(readdirSync(join(a.root, "ui")), ["button.js"]);
  // Renamed here while edited there: both survive.
  write(b.root, { "ui/button.js": "b1\nmore\n" }); await b.ws.publish("edit", pass);
  await a.ws.pull(); assert.equal(read(a.root, "ui/button.js"), "b1\nmore\n");
});
test("a shared file that grows too large stops sharing instead of vanishing", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { "x.txt": "x".repeat(5_000_001) });
  const r = await a.ws.publish("big", pass);
  assert.equal(r.status, "blocked"); assert.match((r as any).detail, /larger than 5 MB/);
  await b.ws.pull(); assert.equal(read(b.root, "x.txt"), LINES);
});
test("switching Git branch pauses syncing instead of publishing the old branch", async (c) => {
  const { a, b } = await pair(c), git = (...x: string[]) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@test.example", ...x], { cwd: a.root, stdio: "pipe" });
  git("add", "x.txt"); git("commit", "-qm", "1"); git("checkout", "-qb", "old");
  rmSync(join(a.root, "gone.txt"));
  const r = await a.ws.publish("oops", pass);
  assert.equal(r.status, "blocked"); assert.match((r as any).detail, /switched Git branch/);
  await assert.rejects(a.ws.pull(), /switched Git branch/);
  await b.ws.pull(); assert.ok(existsSync(join(b.root, "gone.txt")));
  a.ws.resume();
  assert.equal((await a.ws.publish("on purpose", pass)).status, "published");
});
test("a clash in a picture keeps both copies until one is chosen", async (c) => {
  const { a, b } = await pair(c), pic = (n: number) => Buffer.from([0, 1, 2, n]);
  write(a.root, { "logo.png": pic(1) }); await a.ws.publish("l", pass); await b.ws.pull();
  write(a.root, { "logo.png": pic(2) }); await a.ws.publish("l2", pass);
  write(b.root, { "logo.png": pic(3) });
  assert.deepEqual((await b.ws.pull(true)).conflicts, ["logo.png"]);
  assert.deepEqual([readFileSync(join(b.root, "logo.png")), readFileSync(join(b.root, "logo.teammate.png"))], [pic(3), pic(2)]);
  const r = await b.ws.publish("no", pass);
  assert.equal(r.status, "blocked"); assert.match((r as any).detail, /Choose a version of logo\.png/);
  rmSync(join(b.root, "logo.teammate.png"));
  assert.equal((await b.ws.publish("mine", pass)).status, "published");
  assert.equal("logo.teammate.png" in (await a.api.get("changes?from=0")).files, false);
});
test("ignoring a shared file does not delete it from teammates", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { ".gitignore": "gone.txt\n" });
  assert.equal((await a.ws.publish("ignore", pass)).status, "published");
  await b.ws.pull();
  assert.ok(existsSync(join(b.root, "gone.txt")) && existsSync(join(a.root, "gone.txt")));
});
test("a folder can become a file, and a file a folder", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { "lib/one.js": "1", "tool": "t" }); await a.ws.publish("1", pass); await b.ws.pull();
  rmSync(join(a.root, "lib"), { recursive: true }); rmSync(join(a.root, "tool")); write(a.root, { "lib": "now a file", "tool/x.js": "x" });
  await a.ws.publish("2", pass); await b.ws.pull();
  assert.equal(read(b.root, "lib"), "now a file"); assert.equal(read(b.root, "tool/x.js"), "x");
});
test("Windows and Mac line endings are not a clash, and each person keeps their own", async (c) => {
  const { a, b } = await pair(c), dos = LINES.replaceAll("\n", "\r\n");
  write(b.root, { "x.txt": dos });
  assert.deepEqual(b.ws.dirty(), []);
  write(b.root, { "x.txt": dos.replace("seven", "SEVEN") });
  await b.ws.publish("b", pass);
  write(a.root, { "x.txt": LINES.replace("one", "ONE") });
  assert.deepEqual((await a.ws.pull()).merged, ["x.txt"]);
  assert.equal(read(a.root, "x.txt"), LINES.replace("one", "ONE").replace("seven", "SEVEN"));
  await a.ws.publish("a", pass); await b.ws.pull();
  assert.equal(read(b.root, "x.txt"), dos.replace("one", "ONE").replace("seven", "SEVEN"));
  assert.deepEqual(b.ws.dirty(), []);
});
test("an earlier version can be brought back for everyone", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { "x.txt": "bad", "junk.txt": "j" }); rmSync(join(a.root, "gone.txt")); await a.ws.publish("bad", pass);
  await b.ws.restore(1);
  assert.equal((await b.ws.publish("Go back to version 1", pass, { allowDeletes: true })).status, "published");
  await a.ws.pull();
  assert.equal(read(a.root, "x.txt"), LINES); assert.ok(existsSync(join(a.root, "gone.txt")) && !existsSync(join(a.root, "junk.txt")));
});
test("deleting much of the project needs saying so", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, Object.fromEntries(Array.from({ length: 20 }, (_, i) => [`src/${i}.js`, `${i}`]))); await a.ws.publish("many", pass);
  rmSync(join(a.root, "src"), { recursive: true });
  const r = await a.ws.publish("oops", pass);
  assert.equal(r.status, "blocked"); assert.match((r as any).detail, /delete 20 of/);
  assert.equal((await a.ws.publish("meant it", pass, { allowDeletes: true })).status, "published");
});
test("five people sharing at once all get through, with checks repeated as little as possible", async (c) => {
  const w = await world(); c.after(() => w.end());
  const people = []; for (const n of ["ann", "bo", "cy", "di", "ed"]) people.push(await w.person(n, ""));
  write(people[0]!.root, { "a.txt": "start" }); await people[0]!.ws.publish("start", pass);
  await Promise.all(people.map((p) => p.ws.pull()));
  let checks = 0;
  const slow = async () => { checks++; await new Promise((r) => setTimeout(r, 400)); return pass(); };
  const done = await Promise.all(people.map((p) => { write(p.root, { [`${p.name}.txt`]: p.name }); return p.ws.publish(p.name, slow); }));
  assert.deepEqual(done.map((r) => r.status), Array(5).fill("published"));
  assert.ok(checks <= 10, `${checks} checks`);
  assert.equal(Object.keys((await people[0]!.api.get("changes?from=0")).files).length, 6);
});
test("a second database change with the same number is shared with a warning, once", async (c) => {
  const { a, b } = await pair(c);
  write(a.root, { "db/0007_orders.sql": "SELECT 1;\n" }); const one: any = await a.ws.publish("orders", pass); assert.equal(one.status, "published"); assert.equal(one.notice, undefined);
  write(b.root, { "db/0007_coupons.sql": "SELECT 2;\n" }); const two: any = await b.ws.publish("coupons", pass); assert.equal(two.status, "published"); assert.match(two.notice, /0007_coupons\.sql and db\/0007_orders\.sql have the same number/);
  write(b.root, { "db/0007_coupons.sql": "SELECT 3;\n" }); assert.equal((await b.ws.publish("again", pass) as any).notice, undefined);
});
