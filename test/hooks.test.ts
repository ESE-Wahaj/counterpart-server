// Webhooks: what is sent, that it is signed, and what happens when nobody answers.
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { createServer, type Server } from "node:http";
import { after, before, test } from "node:test";
import { until, world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, server: Server, at = "", say = 200, got: { headers: any; body: string; json: any }[] = [], id = "", key = "";
before(async () => {
  server = createServer((q, r) => { let b = ""; q.on("data", (d) => (b += d)).on("end", () => { got.push({ headers: q.headers, body: b, json: JSON.parse(b) }); r.writeHead(say, say === 302 ? { location: "http://127.0.0.1:9/" } : {}); r.end("private words of the receiver"); }); }); await new Promise<void>((r) => server.listen(0, "127.0.0.1", r)); at = `http://127.0.0.1:${(server.address() as any).port}`;
  w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
});
after(async () => { server.closeAllConnections(); server.close(); await w?.end(); });
const arrived = async (n: number) => { await until(`${n} messages`, async () => got.length >= n, 12_000); return got.at(-1)!; };
const hook = async () => (await ali.browser.raw("GET", "hooks").then((r: Response) => r.json())).hooks.find((h: any) => h.id === id);
const ask = (title: string) => sara.browser.raw("POST", "requests", { title, need: "So that people can change their mind, please.", to: ali.id, examples: [] }).then((r: Response) => r.json());

test("only an admin of the project makes one, with a real address and real events", async () => {
  await assert.rejects(sara.browser.raw("GET", "hooks")); await assert.rejects(sara.browser.raw("POST", "hooks", { name: "x", url: at, events: ["request.created"] }));
  await assert.rejects(ali.browser.raw("POST", "hooks", { name: "x", url: "ftp://example.com", events: ["request.created"] }), /must start with/); await assert.rejects(ali.browser.raw("POST", "hooks", { name: "x", url: at, events: ["everything"] }), /no event/); await assert.rejects(ali.browser.raw("POST", "hooks", { name: "x", url: at, events: [] }), /at least one/);
  const made = await (await ali.browser.raw("POST", "hooks", { name: "Our board", url: `${at}/in?token=very-private`, events: ["request.created", "request.changed", "decision.changed"] })).json(); id = made.id; key = made.secret; assert.match(key, /^whsec_[A-Za-z0-9+/]{43}=$/);
  const all = await (await ali.browser.raw("GET", "hooks")).text(); assert.ok(!all.includes(key) && !all.includes("very-private"), "neither the key nor the address is shown again"); assert.ok(!w.db.sql("SELECT encode(sealed, 'escape') FROM hooks").includes("very-private"));
});
test("a request arrives, signed, with its title and without its text", async () => {
  const r = await ask("Cancel an order"), m = await arrived(1); assert.equal(m.json.type, "request.created"); assert.equal(m.json.data.title, "Cancel an order"); assert.equal(m.json.data.from, "Sara"); assert.equal(m.json.data.to, "Ali"); assert.match(m.json.data.url, new RegExp(`/requests/${r.id ?? r.number}$`)); assert.equal(m.json.project.name, "Shop");
  assert.ok(!m.body.includes("change their mind"), "what it says in detail stays here"); assert.ok(!("pull_url" in m.json.data));
  const { "webhook-id": n, "webhook-timestamp": t, "webhook-signature": s } = m.headers; assert.equal(s, "v1," + createHmac("sha256", Buffer.from(key.slice(6), "base64")).update(`${n}.${t}.${m.body}`).digest("base64")); assert.ok(Math.abs(Date.now() / 1000 - Number(t)) < 60);
  const number = r.id ?? r.number, had = got.length; w.db.sql(`UPDATE requests SET state = 'declined' WHERE number = ${number}`); const c = await arrived(had + 1); assert.equal(c.json.type, "request.changed"); assert.equal(c.json.data.state, "declined"); assert.ok(c.json.data.before);
});
test("what nobody chose is not sent, and a decision is", async () => {
  const had = got.length; await ali.browser.raw("POST", "notes", { kind: "note", title: "Just a note", body: "x" }); await ali.browser.raw("POST", "notes", { kind: "decision", title: "Orders are never deleted", body: "Because accounting needs them, and nobody may know." }); const m = await arrived(had + 1); assert.equal(m.json.type, "decision.changed"); assert.equal(m.json.data.title, "Orders are never deleted"); assert.ok(!m.body.includes("accounting")); assert.ok(!got.some((g) => g.body.includes("Just a note")));
});
test("when the other side fails it is tried again later, with the same number, and nothing it says is shown", async () => {
  say = 500; const had = got.length; await ali.browser.raw("POST", `hooks/${id}`, {}); const first = await arrived(had + 1); await until("the failure", async () => Boolean((await hook()).problem)); const h = await hook(); assert.match(h.problem, /error \(500\)/); assert.equal(h.active, true); assert.ok(h.posts[0].next > Date.now() + 30_000 && h.posts[0].next < Date.now() + 90_000, "after a minute"); assert.ok(!JSON.stringify(h).includes("private words"));
  say = 200; w.db.sql("UPDATE hook_posts SET next = now_ms() WHERE next IS NOT NULL"); const second = await arrived(had + 2); assert.equal(second.headers["webhook-id"], first.headers["webhook-id"]); await until("it is well again", async () => !(await hook()).problem); assert.equal((await hook()).posts[0].tries, 2); assert.equal((await hook()).posts[0].next, null);
});
test("a redirect is not followed, a 410 and too many failures switch it off, and a person switches it on", async () => {
  say = 302; await ali.browser.raw("POST", `hooks/${id}`, {}); await until("the redirect is a problem", async () => /302/.test((await hook()).problem ?? "")); w.db.sql("UPDATE hook_posts SET next = NULL");
  say = 410; await ali.browser.raw("POST", `hooks/${id}`, {}); await until("switched off", async () => !(await hook()).active); const had = got.length; await assert.rejects(ali.browser.raw("POST", `hooks/${id}`, {}), /switched off/); await ask("Nobody hears this"); assert.equal(w.db.sql("SELECT count(*) FROM hook_posts WHERE data->>'title' = 'Nobody hears this'").trim(), "0");
  say = 500; await ali.browser.raw("PUT", `hooks/${id}`, { active: true }); assert.equal((await hook()).problem, null); w.db.sql("UPDATE hooks SET fails = 29"); await ali.browser.raw("POST", `hooks/${id}`, {}); await until("enough is enough", async () => !(await hook()).active); assert.equal(got.length, had + 1);
  say = 200; await ali.browser.raw("PUT", `hooks/${id}`, { active: true, events: ["test.finished"] }); w.db.sql("UPDATE hook_posts SET next = NULL"); await ali.browser.raw("POST", `hooks/${id}`, { post: (await hook()).posts[0].id }); await arrived(had + 2);
});
test("what waited while the server was off is sent afterwards, and a deleted one hears nothing", async () => {
  const had = got.length; await w.halt(); w.db.sql(`INSERT INTO hook_posts (hook, event, data) VALUES ('${id}', 'test', '{"page":"settings"}')`); assert.equal(got.length, had); await w.boot(); await arrived(had + 1);
  await ali.browser.raw("DELETE", `hooks/${id}`); assert.equal(w.db.sql("SELECT count(*) FROM hook_posts").trim(), "0"); assert.match(JSON.stringify(await (await ali.browser.raw("GET", "log")).json()), /hook\.removed/);
});
test("ten for a project, and no more", async () => { for (let i = 0; i < 10; i++) w.db.sql(`INSERT INTO hooks (id, project_id, name, sealed, host, events, by_whom) SELECT 'h${i}', project_id, 'x', 'x', 'x', '{}', user_id FROM project_members LIMIT 1`); await assert.rejects(ali.browser.raw("POST", "hooks", { name: "x", url: at, events: ["test.finished"] }), /can have 10/); });
