// What the desktop app needs from a server: a sign-in that begins in the person's own browser, and a copy of everything.
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { Browser, pass, world, write } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any;
before(async () => { w = await world({}); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); });
after(async () => { await w?.end(); });
const ask = () => { const secret = randomBytes(32).toString("hex"); return { secret, challenge: createHash("sha256").update(secret).digest("hex") }; };
const app = () => new Browser({ server: w.url });

test("a pass from the browser signs the app in once, and only the app that asked", async () => {
  const mine = ask(), { pass: p } = await ali.browser.post("/app/pass", { challenge: mine.challenge }), a = app();
  await a.post("/app/enter", { pass: p, secret: mine.secret }); assert.equal((await a.get("/me")).name, "Ali"); assert.notEqual(a.cookie, ali.browser.cookie, "a sign-in of its own");
  await assert.rejects(app().post("/app/enter", { pass: p, secret: mine.secret }), /already used/);
  // Another program that caught the pass does not know the secret, and its try ends the pass.
  const again = (await ali.browser.post("/app/pass", { challenge: mine.challenge })).pass; await assert.rejects(app().post("/app/enter", { pass: again, secret: ask().secret }), /already used/); await assert.rejects(app().post("/app/enter", { pass: again, secret: mine.secret }), /already used/);
  await ali.browser.post("/logout"); assert.equal((await a.get("/me")).name, "Ali", "signing out in the browser leaves the app"); await ali.browser.post("/login", { email: "ali@test.example", password: "a long test password" });
});
test("no pass without a person, without the app, too late, or for a paused account", async () => {
  const q = ask(); await assert.rejects(app().post("/app/pass", { challenge: q.challenge }), /Sign in/); await assert.rejects(ali.browser.post("/app/pass", { challenge: "abc" }), /Start this in/);
  const key = await fetch(`${w.url}/api/app/pass`, { method: "POST", headers: { authorization: `Bearer ${ali.account}`, "content-type": "application/json" }, body: JSON.stringify(q) }); assert.equal(key.status, 403, "a program with a key gets none");
  const { pass: p } = await ali.browser.post("/app/pass", q); const plain = await fetch(`${w.url}/api/app/enter`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ pass: p, secret: q.secret }) }); assert.equal(plain.status, 403, "another website cannot do it");
  w.db.sql("UPDATE app_passes SET expires = 1"); await assert.rejects(app().post("/app/enter", { pass: p, secret: q.secret }), /too long/);
  const late = (await sara.browser.post("/app/pass", q)).pass; w.db.sql(`UPDATE users SET paused = 1 WHERE id = '${sara.id}'`); await assert.rejects(app().post("/app/enter", { pass: late, secret: q.secret })); w.db.sql(`UPDATE users SET paused = NULL WHERE id = '${sara.id}'`);
  assert.equal((await app().get("/about")).passes, true);
});
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
test("a copy of everything holds the code, sheets, conversations and the chat, and goes into another project", async () => {
  write(ali.root, { "src/shop.ts": "export const price = 5;\n", "logo.png": PNG }); assert.equal((await ali.ws.publish("First", pass)).status, "published");
  await ali.browser.post("notes", { kind: "decision", title: "Prices in cents", body: "Always whole numbers." }); await ali.browser.post("sheets", { title: "Plan", columns: [{ name: "Task", type: "text" }] }); await ali.browser.post("talk", { text: "Good morning team" });
  for (const [n, who, shared] of [[901, sara.id, false], [902, sara.id, true]] as const) { w.db.sql(`INSERT INTO chats (project_id, number, user_id, agent, source, title, shared, started, updated) VALUES ('${w.project}', ${n}, '${who}', 'claude', 's${n}', 'Talk ${n}', ${shared}, 1, 1)`); w.db.sql(`INSERT INTO chat_lines (project_id, chat, n, who, at, text) VALUES ('${w.project}', ${n}, 1, 'person', 1, 'words of ${n}')`); }
  const get = (q: string) => fetch(`${w.url}/api/projects/${w.project}/vault${q}`, { headers: { cookie: ali.browser.cookie } });
  const r = await get("?all=1"); assert.match(r.headers.get("content-disposition")!, /shop-everything\.zip/); const data = Buffer.from(await r.arrayBuffer());
  const at = join(w.dir, "all"); mkdirSync(at); writeFileSync(join(at, "all.zip"), data); assert.equal(spawnSync("python", ["-I", "-m", "zipfile", "-e", join(at, "all.zip"), at]).status, 0);
  const read = (f: string) => readFileSync(join(at, "shop", f)); assert.equal(read("code/src/shop.ts").toString(), "export const price = 5;\n"); assert.deepEqual(read("code/logo.png"), PNG);
  assert.match(read("vault/Decisions/Prices in cents.md").toString(), /whole numbers/); assert.match(read("Team chat.md").toString(), /\*\*Ali\*\*.*\n\nGood morning team/); assert.match(readdirSync(join(at, "shop/sheets")).join(), /Plan\.csv/); assert.match(read("Read me first.md").toString(), /Keys and secrets are not in it/);
  assert.deepEqual(readdirSync(join(at, "shop/conversations")), ["902 Talk 902.md"], "nobody gets a conversation that was not shared with them");
  // Into another project: only what a vault can hold, and it is that project's own from then on.
  const other = await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Copy", area: "" }); const put = await fetch(`${w.url}/api/projects/${other.id}/vault`, { method: "POST", headers: { "x-counterpart": "1", cookie: ali.browser.cookie, "content-type": "application/zip" }, body: data }), said = await put.json() as any;
  assert.equal(put.status, 200, JSON.stringify(said)); assert.deepEqual(said.added, ["Prices in cents"]); assert.equal((await ali.browser.get(`/projects/${other.id}/notes`)).length, 1);
  assert.match((await get("")).headers.get("content-disposition")!, /shop-vault\.zip/);
});
