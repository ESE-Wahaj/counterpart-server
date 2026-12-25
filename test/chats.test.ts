import assert from "node:assert/strict";
import { appendFileSync, mkdirSync, mkdtempSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { Chats, clean, conversations, linesOf } from "../src/client/chats.ts";
import { pass, world, write } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any;
const home = mkdtempSync(join(tmpdir(), "cp-chats-")), T0 = Date.now() - 60_000, iso = (ms: number) => new Date(T0 + ms).toISOString();
process.env.CLAUDE_CONFIG_DIR = join(home, "claude"); process.env.CODEX_HOME = join(home, "codex");
const claude = (root: string, name: string, ...lines: object[]) => { const d = join(home, "claude", "projects", root.replace(/[^a-zA-Z0-9]/g, "-")); mkdirSync(d, { recursive: true }); const f = join(d, `${name}.jsonl`); appendFileSync(f, lines.map((l) => `${JSON.stringify(l)}\n`).join("")); return f; };
const person = (t: string, at = 0, more = {}) => ({ type: "user", timestamp: iso(at), message: { role: "user", content: t }, ...more }), agent = (at: number, ...content: object[]) => ({ type: "assistant", timestamp: iso(at), message: { role: "assistant", content } });
before(async () => { w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); write(ali.root, { "src/orders.js": "1\n" }); await ali.ws.publish("Start", pass); await sara.ws.pull(); });
after(() => w.end());

test("private things are taken out before anything leaves the computer", () => {
  const key = `sk-ant-${"a1B2".repeat(10)}`, t = clean(`use ${key} and DB_PASSWORD=hunter2hunter and postgres://bob:s3cretpw@db/x, mail bob@example.com, Authorization: Bearer abcdefghijklmnop1234, my-own-secret-value`, ["my-own-secret-value"]);
  for (const s of [key, "hunter2hunter", "s3cretpw", "bob@example.com", "abcdefghijklmnop1234", "my-own-secret-value"]) assert.ok(!t.includes(s), s);
  assert.equal(clean("The token expires after 15 minutes. git@github.com:a/b.git"), "The token expires after 15 minutes. git@github.com:a/b.git", "ordinary words stay");
});
test("reads Claude Code, Codex and Gemini, without what tools printed", () => {
  const root = process.platform === "win32" ? "C:\\work\\shop" : "/work/shop", at = join(root, "src", "a.js");
  const c = (l: object) => linesOf("claude", JSON.stringify(l), root).map((x) => [x.who, x.text, x.file]);
  assert.deepEqual(c(person("<system-reminder>be nice</system-reminder>Add refunds")), [["person", "Add refunds", undefined]]); assert.deepEqual(c(person("x", 0, { isMeta: true })), []); assert.deepEqual(c({ type: "user", timestamp: iso(0), message: { content: [{ type: "tool_result", content: "SECRET OUTPUT" }] } }), []);
  assert.deepEqual(c(agent(1, { type: "thinking", thinking: "hm" }, { type: "text", text: "Done." }, { type: "tool_use", name: "Edit", input: { file_path: at } }, { type: "tool_use", name: "Edit", input: { file_path: join(root, "..", "other", "b.js") } })), [["agent", "Done.", undefined], ["step", "Changes src/a.js", "src/a.js"], ["step", c(agent(1, { type: "tool_use", name: "Edit", input: { file_path: join(root, "..", "other", "b.js") } }))[0]![1], undefined]]);
  for (const [r, f] of [["/work/shop", "/work/other/b.js"], ["/work/shop", "/work/shop-old/b.js"], ["C:\\work\\shop", "C:\\work\\other\\b.js"]]) assert.equal(linesOf("claude", JSON.stringify(agent(1, { type: "tool_use", name: "Edit", input: { file_path: f } })), r!)[0]!.file, undefined, `${f} is not in ${r}`);
  const x = (p: object) => linesOf("codex", JSON.stringify({ timestamp: iso(0), type: "response_item", payload: p }), root).map((l) => [l.who, l.text, l.file]);
  assert.deepEqual(x({ type: "message", role: "user", content: [{ type: "input_text", text: "Fix it" }] }), [["person", "Fix it", undefined]]); assert.deepEqual(x({ type: "message", role: "user", content: [{ type: "input_text", text: "<environment_context>x</environment_context>" }] }), []); assert.deepEqual(x({ type: "custom_tool_call", name: "apply_patch", input: "*** Begin Patch\n*** Update File: src/a.js\n@@\n*** End Patch" }), [["step", "Changes src/a.js", "src/a.js"]]); assert.deepEqual(x({ type: "function_call_output", output: "SECRET" }), []);
  const g = (l: object) => linesOf("gemini", JSON.stringify({ timestamp: iso(0), ...l }), root).map((x) => [x.who, x.text, x.file]);
  assert.deepEqual(g({ type: "user", content: [{ text: "Hi" }] }), [["person", "Hi", undefined]]); assert.deepEqual(g({ type: "user", content: [{ functionResponse: { response: { output: "SECRET" } } }] }), []); assert.deepEqual(g({ type: "gemini", content: "Hello", toolCalls: [{ name: "replace", args: { file_path: at } }] }), [["step", "Changes src/a.js", "src/a.js"]]);
});
test("a conversation is collected once, only from this folder, and private until its person shares it", async () => {
  claude(ali.root, "one", person("An older question", -3_600_000), person("Let people cancel an order. The key is sk-ant-" + "zz9Y".repeat(10)), agent(Date.now() - T0, { type: "text", text: "A cancelled order is marked, because accounting needs the row." }, { type: "tool_use", name: "Edit", input: { file_path: join(ali.root, "src", "orders.js") } })); claude(join(home, "elsewhere"), "two", person("Private talk elsewhere"));
  const kept = new Chats(ali.root, ali.api, async () => []); assert.equal(await kept.collect(T0 - 1000, false), 3); assert.equal(await kept.collect(T0 - 1000, false), 0); assert.equal(await new Chats(ali.root, ali.api, async () => []).collect(T0 - 1000, false), 0, "also after a restart");
  const { chats } = await ali.browser.get("chats"); assert.equal(chats.length, 1); assert.match(chats[0].title, /Let people cancel an order/); assert.equal(chats[0].shared, false);
  const all = await ali.browser.get(`chats/${chats[0].number}`); assert.deepEqual(all.said.map((s: any) => s.who), ["person", "agent", "step"]); assert.doesNotMatch(JSON.stringify(all), /zz9Y|older question|elsewhere/); assert.deepEqual(all.files, ["src/orders.js"]);
  const no = async () => { assert.equal((await sara.browser.get("chats")).chats.length, 0); assert.equal((await sara.browser.get("chats?q=accounting")).chats.length, 0); await assert.rejects(sara.browser.get(`chats/${chats[0].number}`), /not shared/); assert.ok(!(await sara.browser.get("search?q=accounting")).some((h: any) => h.kind === "chat")); }; await no();
  await assert.rejects(sara.browser.raw("PUT", `chats/${chats[0].number}`, { shared: true }), /Only the person/); await assert.rejects(ali.api.raw("PUT", `chats/${chats[0].number}`, { shared: true }), /Only a person/, "an agent cannot share it");
  await ali.browser.raw("PUT", `chats/${chats[0].number}`, { shared: true }); const hit = (await sara.browser.get("chats?q=accounting")).chats[0]; assert.match(hit.found, /«accounting»/); assert.equal(hit.mine, false); await ali.browser.raw("PUT", `chats/${chats[0].number}`, { shared: false }); await no(); await ali.browser.raw("PUT", `chats/${chats[0].number}`, { shared: true });
});
test("a conversation leads to the version that was really shared, and back again", async () => {
  write(ali.root, { "src/orders.js": "2\n" }); await ali.ws.publish("Cancel an order", pass); write(ali.root, { "src/other.js": "9\n" }); await ali.ws.publish("Unrelated", pass);
  const n = (await sara.browser.get("chats")).chats[0].number, c = await sara.browser.get(`chats/${n}`); assert.deepEqual(c.versions.map((v: any) => [v.version, v.message]), [[2, "Cancel an order"]]);
  assert.equal((await sara.browser.get("chats?version=2")).chats[0].number, n); assert.equal((await sara.browser.get("chats?version=3")).chats.length, 0); assert.equal((await sara.browser.get("chats?file=src/orders.js")).chats.length, 1); assert.equal((await sara.browser.get("chats?file=src/other.js")).chats.length, 0);
});
test("when an agent does not say which file it changed, the folder shows it, unless two agents were talking", async () => {
  const f = claude(sara.root, "s1", person("Change it with a script", 0)), kept = new Chats(sara.root, sara.api, async () => []); await kept.collect(T0 - 1000, false);
  kept.changed(["src/by-script.js"]); await kept.collect(T0 - 1000, false); assert.equal((await sara.browser.get("chats?file=src/by-script.js")).chats.length, 1);
  claude(sara.root, "s2", person("Another agent", 0)); await kept.collect(T0 - 1000, false); kept.changed(["src/who-knows.js"]); await kept.collect(T0 - 1000, false); assert.equal((await sara.browser.get("chats?file=src/who-knows.js")).chats.length, 0);
  utimesSync(f, 1, 1); assert.equal(conversations(sara.root, T0).length, 1, "old files are not read again");
});
test("an agent without files of its own can save, search and read, and never sees private ones of others", async () => {
  const tool = async (b: any, name: string, args: object) => { const { token } = await b.post("tokens", { name: "Antigravity", scopes: ["code:read", "requests", "notes"] }), r = await fetch(`${w.url}/mcp/${w.org}/shop`, { method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) }); return (await r.json() as any).result; };
  const s = (await tool(sara.browser, "save_chat", { title: "Offline orders", text: "Queue them on the phone, because trains have no signal.", files: ["src/queue.js"] })).structuredContent; assert.equal(s.saved, true);
  assert.equal((await tool(sara.browser, "search_chats", { words: "trains" })).structuredContent.conversations[0].with, "Antigravity"); assert.equal((await tool(ali.browser, "search_chats", { words: "trains" })).structuredContent.conversations.length, 0); assert.equal((await tool(ali.browser, "read_chat", { number: s.number })).isError, true); assert.match((await tool(sara.browser, "read_chat", { number: s.number })).structuredContent.text, /no signal/);
});
test("only its person deletes a private one, deleting is real, and an admin sets how long they stay", async () => {
  const mine = (await sara.browser.get("chats?person=" + sara.id)).chats[0].number; await assert.rejects(ali.browser.raw("DELETE", `chats/${mine}`), /No such/); await sara.browser.raw("DELETE", `chats/${mine}`); assert.equal(w.db.sql(`SELECT count(*) FROM chat_lines WHERE project_id = '${w.project}' AND chat = ${mine}`).trim(), "0");
  await assert.rejects(sara.browser.raw("PUT", "chats", { on: false, days: 30 }), /role/); await ali.browser.raw("PUT", "chats", { on: false, days: 30 }); await assert.rejects(ali.api.post("chats", { source: "x", agent: "Codex", from: 0, lines: [{ who: "person", text: "hi" }] }), /switched conversations off/);
});
