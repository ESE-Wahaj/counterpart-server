import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { after, before, test } from "node:test";
import { fillIn, grantSecret, mySecrets, openOnce, reachNewComputers, readRun, setSecret } from "../src/client/secrets.ts";
import { seal, unseal } from "../src/shared/crypto.ts";
import { world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, reader: any;
before(async () => { w = await world({ SERVER_KEY: "a-long-enough-key-for-the-tests-of-talk" }); ali = await w.person("Ali", "server"); sara = await w.person("Sara Khan", "app"); reader = await w.person("Rea", "", { role: "read" }); });
after(() => w.end());
const news = async (p: any) => (await p.browser.get("/me/news")).list.filter((n: any) => !n.seen), kinds = async (p: any) => (await news(p)).map((n: any) => `${n.kind} ${n.about}`);
const clear = (...all: any[]) => Promise.all(all.map((p) => p.browser.post("/me/news", { all: true })));
const agent = async (p: any, scopes = ["requests", "notes"]) => { const { token } = await p.browser.post("tokens", { name: "Claude", scopes }); return async (name: string, args: object = {}) => { const r = await fetch(`${w.url}/mcp/${w.org}/shop`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) }), j = await r.json() as any; if (j.result?.isError || !j.result) throw new Error(j.result?.content[0].text ?? j.error?.message ?? j.error); const t = j.result.content[0].text; try { return JSON.parse(t); } catch { return t; } }; };

test("people and agents talk in one place, and whoever is named hears of it", async () => {
  const ai = await agent(sara), first = await ali.browser.post("talk", { text: "@Sara Khan how is the login going?" });
  assert.deepEqual(first.told, ["Sara Khan"]); assert.deepEqual(await kinds(sara), [`mention m:${first.id}`]); assert.deepEqual(await kinds(reader), []);
  assert.equal((await ai("project_brief")).waits_for_your_user[0].title, "@Sara Khan how is the login going?", "her agent knows it too");
  const back = await ai("post_message", { text: "Done since this morning.", reply_to: first.id }); assert.match(back.url, new RegExp(`/shop/talk/${first.id}$`));
  assert.deepEqual(await kinds(ali), [`reply m:${back.id}`]);
  const { messages } = await ali.browser.get("talk"); assert.equal(messages.length, 1, "answers stay in their thread"); assert.equal(messages[0].replies, 1);
  const thread = (await ali.browser.get(`talk?thread=${first.id}`)).messages; assert.deepEqual(thread.map((m: any) => [m.author, m.app]), [["Ali", ""], ["Sara Khan", "Claude"]]);
  await assert.rejects(ai("post_message", { text: `the key is sk-ant-${"a1B2".repeat(12)}` }), /looks like a real/); await assert.rejects(ali.browser.post("talk", { text: " " }), /Write something/);
  assert.ok((await ali.browser.get("search?q=morning")).some((h: any) => h.id === `m:${back.id}`));
  await assert.rejects(sara.browser.raw("PUT", `talk/${first.id}`, { text: "changed" }), /Only its author/); await assert.rejects(sara.browser.raw("PUT", `talk/${first.id}`, { gone: true }), /author or an admin/);
  await reader.browser.post("talk", { text: "I may write here too" });
  await ali.browser.post("looked/talk"); assert.deepEqual(await kinds(ali), []); assert.equal((await ali.browser.get("glance")).talk, 0); assert.ok((await sara.browser.get("glance")).talk >= 1);
  const other = await w.signup("Stranger"); await assert.rejects(other.get(`/projects/${w.project}/talk`), /No such project/); await assert.rejects(other.get(`/projects/${w.project}/timeline`), /No such project/); await clear(ali, sara);
});
test("a message becomes a request, a decision or a note, and keeps the way back", async () => {
  const m = await sara.browser.post("talk", { text: "We need two test accounts on staging\nWith a rider and a driver." }), r = await sara.browser.post(`talk/${m.id}/make`, { as: "request", to: "Ali" });
  const made = await ali.browser.get(`requests/${r.made.slice(2)}`); assert.equal(made.title, "We need two test accounts on staging"); assert.match(made.need, new RegExp(`/talk/${m.id}`)); assert.equal(made.state, "pending");
  assert.deepEqual(await kinds(ali), [`approve ${r.made}`]); const n = (await news(ali))[0]; assert.equal(n.canApprove, true); assert.match(n.need, /a rider and a driver/, "the whole request is in the news");
  await assert.rejects(sara.browser.post(`talk/${m.id}/make`, { as: "note" }), /already turned into request #/);
  await ali.browser.post(`requests/${made.id}/decline`, { reason: "We have them" }); assert.deepEqual(await kinds(ali), [], "what is decided is no news any more"); assert.deepEqual(await kinds(sara), [`result ${r.made}`]);
  const d = await ali.browser.post("talk", { text: "Money is counted in cents" }), dec = await ali.browser.post(`talk/${d.id}/make`, { as: "decision" }); assert.equal((await ali.browser.get(`notes/${dec.made.slice(2)}`)).kind, "decision");
  const about = await sara.browser.post("talk", { text: "Also for tips?", about: dec.made }); assert.deepEqual(await kinds(ali), [`reply m:${about.id}`], "whoever wrote the note hears an answer to it"); assert.equal((await ali.browser.get(`talk?about=${dec.made}`)).messages.length, 1);
  await assert.rejects(sara.browser.post("talk", { text: "x", about: "n:999" }), /not there any more/); await clear(ali, sara);
});
test("everybody hears what waits for them, and nobody hears about themselves", async () => {
  const ai = await agent(sara); await ai("write_note", { title: "Use Postgres", body: "Because we know it", kind: "decision" }); const about = (await news(ali))[0].about;
  assert.deepEqual([await kinds(ali), await kinds(sara), await kinds(reader)], [[`approve ${about}`], [`approve ${about}`], []], "her own AI proposed it, so she can accept it too");
  await ali.browser.post(`notes/${about.slice(2)}/accept`, { edition: 1 }); assert.deepEqual([await kinds(ali), await kinds(sara)], [[], []]);
  await sara.browser.post("notes", { title: "Where I stopped", kind: "handoff", body: "Half way" }); assert.match((await kinds(ali))[0], /^handoff/); assert.deepEqual(await kinds(sara), []);
  await clear(ali); const q = await ai("ask_teammate", { title: "Health check", need: "GET /health", to: "Ali" }); assert.deepEqual(await kinds(ali), [`approve r:${q.id}`]);
  await assert.rejects(ali.browser.post("/me/push", { endpoint: "https://evil.example/x" }), /do not know/); assert.match((await ali.browser.get("/me/push")).key, /^B[\w-]{86}$/); await clear(ali, sara);
});
test("one timeline shows it all, and can be narrowed", async () => {
  const ai = await agent(ali); await ai("start_work", { what: "Counting money" }); await ai("finish_work", { message: "Money is counted" });
  const { items } = await sara.browser.get("timeline?most=200"), has = (k: string, did?: string) => items.some((i: any) => i.kind === k && (!did || i.did === did));
  for (const [k, d] of [["message", "wrote"], ["message", "answered"], ["request", "asked"], ["request", "declined"], ["decision"], ["handoff"], ["work", "started"], ["work", "finished"], ["change"]] as const) assert.ok(has(k, d), `${k} ${d ?? ""}`);
  assert.ok(items.every((x: any, i: number) => !i || items[i - 1].at >= x.at)); assert.ok(!items.some((i: any) => /^(token|app|invite)/.test(i.did)), "who connected what is for admins"); assert.ok((await ali.browser.get("timeline?most=200")).items.some((i: any) => i.did.startsWith("token")));
  assert.ok((await sara.browser.get(`timeline?who=${ali.id}`)).items.every((i: any) => i.byId === ali.id)); assert.ok((await sara.browser.get("timeline?formal=0")).items.every((i: any) => !i.formal)); assert.ok((await sara.browser.get("timeline?agents=1")).items.every((i: any) => i.app)); assert.deepEqual([...new Set((await sara.browser.get("timeline?area=app")).items.map((i: any) => i.byId))], [sara.id]);
  await sara.browser.post("looked/timeline"); assert.equal((await sara.browser.get("glance")).fresh, 0); await ali.browser.post("talk", { text: "News" }); assert.equal((await sara.browser.get("glance")).fresh, 1);
  const lately = await ai("whats_new", { hours: 1 }); assert.ok(lately.happened.length > 5); await assert.rejects((await agent(ali, ["notes"]))("whats_new"), /not allowed/);
});
test("a request says what it has to say, and a rule can allow only some kinds", async () => {
  const ai = await agent(sara); await assert.rejects(ai("ask_teammate", { title: "Broken", need: "It breaks", to: "Ali", kind: "bug" }), /also needs: steps, happened, expected/); await assert.rejects(ai("ask_teammate", { title: "x", need: "y", to: "Ali", kind: "api", why: "z", route: "GET /x" }), /example_calls/);
  const bug = await ai("ask_teammate", { title: "Broken", need: "It breaks", to: "Ali", kind: "bug", steps: "Open it", happened: "White page", expected: "The map" }); const b = await ali.browser.get(`requests/${bug.id}`); assert.match(b.need, /\*\*Steps\*\*\nOpen it/); assert.equal(bug.state, "pending");
  const rule = { who: sara.id, mode: "auto", perDay: 2, days: 7, kinds: ["question"] }; await ali.browser.raw("PUT", "rules", { owner: "project", ...rule }); await ali.browser.raw("PUT", "rules", { owner: "me", ...rule });
  assert.equal((await ai("ask_teammate", { title: "Which port?", need: "For staging", to: "Ali", kind: "question" })).state, "approved"); assert.equal((await ai("ask_teammate", { title: "Build it", need: "All of it", to: "Ali", kind: "change" })).state, "pending", "another kind waits for a person");
  assert.equal((await ai("ask_teammate", { title: "No kind", need: "Said nothing", to: "Ali" })).state, "pending"); await assert.rejects(ali.browser.raw("PUT", "rules", { owner: "project", ...rule, kinds: ["everything"] }), /Pick kinds/); await clear(ali, sara);
});

// ---- a key for a person ----
const web = async (p: any) => { const { publicKey, privateKey } = generateKeyPairSync("x25519"), pub = publicKey.export({ type: "spki", format: "der" }).toString("base64"), id = (await p.browser.post("secrets/browser", { publicKey: pub, name: "Firefox" })).id as string; return { id, pub, open: (s: string, name: string) => unseal(s, pub, privateKey.export({ type: "pkcs8", format: "der" }).toString("base64"), name) }; };
test("a founder without the program hands over a key from the browser", async () => {
  const mine = await web(ali), value = "some-rider-0123456789"; await ali.browser.post("secrets/RIDER_KEY/set", { sealed: { [mine.id]: seal(value, mine.pub, "RIDER_KEY") }, purpose: "rider app test builds" });
  const members = (await ali.browser.get("brief")).members.find((m: any) => m.id === sara.id).devices; await ali.browser.post("secrets/RIDER_KEY/grant", { user: sara.id, every: true, sealed: Object.fromEntries(members.map((d: any) => [d.id, seal(value, d.publicKey, "RIDER_KEY")])) });
  assert.deepEqual(await kinds(sara), ["secret s:RIDER_KEY"]); assert.deepEqual(await mySecrets(sara.api, sara.local), { RIDER_KEY: value }); assert.ok(!w.db.sql("SELECT string_agg(value, ' ') FROM sealed").includes(value));
  const ai = await agent(sara); assert.equal((await ai("secret_status", { name: "RIDER_KEY" })).secrets[0].status, "available"); assert.ok(!JSON.stringify(await ai("secret_status")).includes(value)); assert.equal((await ai("secret_status", { name: "NOPE" })).status, "unknown");
  assert.equal((await (await agent(ali))("secret_status", { name: "RIDER_KEY" })).secrets[0].purpose, "rider app test builds");
  await assert.rejects(ali.browser.post("secrets/RIDER_KEY/grant", { user: reader.id, every: true }), /only read/); await assert.rejects(sara.browser.post("secrets/RIDER_KEY/grant", { user: ali.id, every: true }), /Only the secret's owner/);
  const theirs = await web(sara); await assert.rejects(ali.browser.get(`secrets/mine?device=${theirs.id}`), /no key/, "nobody uses somebody else's browser"); assert.equal((await ali.browser.get("secrets"))[0].access.find((a: any) => a.member === sara.id).computersMissing, 1, "her new browser has no copy yet");
  await assert.rejects(ali.browser.post("secrets/browser", { publicKey: "nonsense" }), /cannot use/); await clear(sara);
});
test("a new computer gets it by itself, a new value reaches everybody, and it ends when it should", async () => {
  await setSecret(ali.api, ali.local, "MAPS_KEY", "maps-value-1", { purpose: "maps", remindDays: 1 }); await grantSecret(ali.api, ali.local, "MAPS_KEY", "Sara Khan", { every: true });
  const laptop = await sara.computer("saras-laptop"); assert.deepEqual(await mySecrets(laptop.api, laptop.local), {}); assert.ok(await reachNewComputers(ali.api, ali.local) >= 1); assert.equal((await mySecrets(laptop.api, laptop.local)).MAPS_KEY, "maps-value-1"); assert.equal(await reachNewComputers(ali.api, ali.local), 0, "once is enough");
  assert.deepEqual(await setSecret(ali.api, ali.local, "MAPS_KEY", "maps-value-2"), ["Sara Khan"]); assert.equal((await mySecrets(laptop.api, laptop.local)).MAPS_KEY, "maps-value-2");
  await grantSecret(ali.api, ali.local, "MAPS_KEY", "Sara Khan", { every: true, uses: 1, days: 3 }); assert.equal((await mySecrets(laptop.api, laptop.local)).MAPS_KEY, undefined, "one with a number of uses has to be asked for");
  const take = async () => laptop.api.post("secrets/take", { names: ["MAPS_KEY"] }) as Promise<any>; assert.equal((await take()).secrets.filter((s: any) => s.name === "MAPS_KEY").length, 1); assert.deepEqual((await take()).missing, ["MAPS_KEY"]);
  const both = await grantSecret(ali.api, ali.local, "MAPS_KEY", "Sara Khan", { every: true, uses: 1 }).then(() => Promise.all([take(), take(), take(), take()])); assert.equal(both.filter((r) => !r.missing.length).length, 1, "four at once still get it one time");
  await grantSecret(ali.api, ali.local, "MAPS_KEY", "Sara Khan", { every: true, days: 1 }); w.db.sql("UPDATE grants SET until = 1 WHERE name = 'MAPS_KEY' AND until IS NOT NULL"); assert.equal((await mySecrets(laptop.api, laptop.local)).MAPS_KEY, undefined, "its time is over");
});
test("what is opened once is gone everywhere", async () => {
  await setSecret(ali.api, ali.local, "ENV_KEY", "keep-this-yourself"); await grantSecret(ali.api, ali.local, "ENV_KEY", "Sara Khan", { once: true, every: true });
  assert.equal((await mySecrets(sara.api, sara.local)).ENV_KEY, undefined, "no program gets it"); assert.deepEqual(((await sara.api.post("secrets/take", { names: ["ENV_KEY"] })) as any).missing, ["ENV_KEY"]); assert.equal((await (await agent(sara))("secret_status", { name: "ENV_KEY" })).secrets[0].status, "to be opened once");
  const put: string[] = [], clip = async (t: string) => { put.push(t); return true; }; await assert.rejects(openOnce(sara.api, sara.local, "ENV_KEY", async () => "no", clip, 0), /still waits/); await assert.rejects(openOnce(sara.api, sara.local, "ENV_KEY", async () => "ENV_KEY", async () => false, 0), /no clipboard/);
  await openOnce(sara.api, sara.local, "ENV_KEY", async () => "ENV_KEY", clip, 0); assert.deepEqual(put.slice(-2), ["keep-this-yourself", " "]);
  await assert.rejects(openOnce(sara.api, sara.local, "ENV_KEY", async () => "ENV_KEY", clip, 0), /opened already/); await assert.rejects(sara.api.post("secrets/ENV_KEY/open"), /opened already/); assert.equal(w.db.sql(`SELECT count(*) FROM sealed v JOIN tokens t ON t.id = v.device_id WHERE v.name = 'ENV_KEY' AND t.user_id = '${sara.id}'`), "0");
  assert.ok((await kinds(ali)).includes("opened s:ENV_KEY")); const a = (await ali.browser.get("secrets")).find((s: any) => s.name === "ENV_KEY").access.find((x: any) => x.member === sara.id); assert.equal(a.openedOn, "Sara Khan"); assert.ok(a.opened);
  const seen = (await reader.browser.get("timeline?kinds=secret")).items; assert.ok(seen.some((i: any) => i.did === "secret.open")); assert.ok(!JSON.stringify(seen).includes("keep-this")); await clear(ali, sara);
});
test("a build gets a key as an argument, the same in every shell", () => {
  assert.deepEqual(readRun(["--as-define", "APP_RIDER_KEY=RIDER_KEY", "--with=A,B", "--", "flutter", "run", "--as-define"]), { defines: [["APP_RIDER_KEY", "RIDER_KEY"]], named: ["A", "B"], command: ["flutter", "run", "--as-define"] }); assert.deepEqual(readRun(["npm", "start"]).command, ["npm", "start"]);
  assert.deepEqual(fillIn(["x", "--k={{RIDER_KEY}}"], [["W", "RIDER_KEY"]], { RIDER_KEY: "abc-123" }, true), ["x", "--k=abc-123", "--dart-define=W=abc-123"]); assert.throws(() => fillIn(["x", "{{NOPE}}"], [], {}, false), /not available/);
  for (const bad of ["a&calc", "a%PATH%", "a\"b", "a b", "a\n"]) assert.throws(() => fillIn(["{{K}}"], [], { K: bad }, true), /Windows would change/); assert.deepEqual(fillIn(["{{K}}"], [], { K: "a&b" }, false), ["a&b"]);
});
