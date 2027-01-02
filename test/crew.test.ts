import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fakeLlm, type Seen, type Turn } from "./fake-llm.ts";
import { freePort, until, world } from "./helpers.ts";

let brain: (s: Seen) => Turn = () => ({ say: "ok" });
const llm = fakeLlm(await freePort(), (s) => brain(s));
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, key = "";
before(async () => { w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "server"); sara = await w.person("Sara", "app"); });
after(async () => { llm.end(); await w.end(); });
const put = async (who: any, path: string, body: object) => (await who.browser.raw("PUT", path, body)).json() as Promise<any>;
const done = async (id: number, state = "done") => { let r: any; await until(`run ${id} to be ${state}`, async () => { r = await ali.browser.get(`crew/runs/${id}`); if (r.state !== state && r.state !== "running") throw new Error(`${r.state}: ${r.error}${r.answer}`); return r.state === state; }); return r; };
const READ = ["project_brief", "search", "read_note", "read_file", "list_files"];

test("a key is tried, locked, and never shown", async () => {
  await assert.rejects(put(sara, "crew/keys", { name: "x", provider: "anthropic", key: "good-key-1", url: llm.url }), /role/);
  await assert.rejects(put(ali, "crew/keys", { name: "x", provider: "anthropic", key: "bad-key-123", url: llm.url }), (e: Error) => /refused the key/.test(e.message) && !e.message.includes("bad-key"));
  const k = await put(ali, "crew/keys", { name: "Claude", provider: "anthropic", key: "good-key-1234", url: llm.url }); key = k.id; assert.deepEqual(k.models, ["big-1", "small-1"]);
  const l = await sara.browser.get("crew"); assert.equal(l.keys[0].tail, "1234"); assert.ok(!JSON.stringify(l).includes("good-key"));
});

test("an agent that leads hands parts to others at the same time, and everything stays under the rules", async () => {
  await ali.browser.post("notes", { title: "Table numbers", body: "Tables go from 1 to 40.", kind: "note" });
  const scout = await put(ali, "crew/agents", { name: "Scout", job: "Finds things in the code", key, model: "small-1", tools: READ }), writer = await put(ali, "crew/agents", { name: "Writer", job: "Writes notes", key, model: "small-1", tools: [...READ, "write_note", "ask_for_secret", "report_tests"] });
  assert.deepEqual((await sara.browser.get("crew")).agents.find((a: any) => a.name === "Writer").tools.sort(), [...READ, "write_note"].sort(), "it cannot be given what belongs to one person");
  await assert.rejects(put(ali, "crew/agents", { name: "scout", job: "x", key, model: "m" }), /already/); await assert.rejects(put(sara, "crew/agents", { name: "Mine", job: "x", key, model: "m" }), /role/);
  const lead = await put(ali, "crew/agents", { name: "Lead", job: "Divides the work", key, model: "claude-opus-5-6", effort: "medium", leads: true, tools: READ, helpers: [scout.id, writer.id] });
  let together = 0, most = 0;
  brain = (s) => {
    if (s.system.startsWith("You are Lead")) return s.turns === 0 ? { say: "I split this.", calls: [["delegate", { agent: "Scout", task: "Find the table numbers" }], ["delegate", { agent: "Writer", task: "Write a decision about them" }]] } : { say: `Together: ${s.last}` };
    together++; most = Math.max(most, together); setTimeout(() => together--, 350);
    if (s.system.startsWith("You are Scout")) return s.turns === 0 ? { calls: [["read_note", { title: "Table numbers" }]], wait: 400 } : { say: /1 to 40/.test(s.last) ? "Tables go to 40." : `nothing: ${s.last}` };
    return s.turns === 0 ? { calls: [["write_note", { title: "Tables", body: "1 to 40", kind: "decision" }], ["ask_for_secret", { name: "X" }]], wait: 400 } : { say: s.last.includes("no tool called ask_for_secret") ? "Written." : s.last };
  };
  const { id } = await sara.browser.post("crew/runs", { agent: lead.id, task: "What are the table numbers?" }), r = await done(id);
  assert.match(r.answer, /Tables go to 40\./); assert.match(r.answer, /Written\./); assert.equal(r.helpers.length, 2); assert.equal(most, 2, "both worked at once"); assert.equal(r.spent, 6 * 1050); assert.deepEqual(r.steps.map((s: any) => s.kind), ["say", "delegate", "delegate"]); assert.ok(r.helpers[0].steps.some((s: any) => s.what === "read_note" && s.ok));
  // It wrote as Sara's agent. A decision by an agent waits for a person.
  const note = (await ali.browser.get("notes")).find((n: any) => n.title === "Tables"); assert.equal(note.state ?? note.status, "proposed", JSON.stringify(note));
  // The history goes back unchanged, and only the lead can delegate.
  const mine = llm.seen.filter((s) => s.system.startsWith("You are Lead")); assert.equal(mine[1]!.raw.messages[1].content[0].type, "thinking"); assert.equal(mine[1]!.raw.messages[2].content.length, 2, "all results in one message"); assert.equal(mine[0]!.raw.fallbacks, "default"); assert.ok(mine[0]!.tools.includes("delegate"));
  assert.ok(llm.seen.filter((s) => s.system.startsWith("You are Scout")).every((s) => !s.tools.includes("delegate") && !s.tools.includes("ask_person"))); assert.ok(!mine[0]!.tools.some((t) => /approve|secret|chat/.test(t)));
  assert.ok((await sara.browser.get("tokens")).every((t: any) => t.kind !== "crew")); assert.equal(w.db.sql("SELECT count(*) FROM tokens WHERE kind = 'crew'"), "0");
  assert.ok((await sara.browser.get("/me/news")).list.some((n: any) => n.kind === "result" && n.about === `a:${id}`));
});

test("it asks a person, waits, and goes on with everything it knew, also in the other two formats", async () => {
  for (const provider of ["openai", "other"]) {
    const k = await put(ali, "crew/keys", { name: provider, provider, key: "good-key-9", url: llm.url }), a = await put(ali, "crew/agents", { name: `Asks ${provider}`, job: "Asks", key: k.id, model: "m", tools: READ });
    brain = (s) => s.turns === 0 ? { say: "Hm.", calls: [["search", { query: "table" }], ["ask_person", { question: "Which floor?" }]] } : { say: `Got: ${s.last}` };
    const { id } = await ali.browser.post("crew/runs", { agent: a.id, task: "Go" }), q = await done(id, "waiting"); assert.equal(q.question, "Which floor?");
    await ali.browser.post(`crew/runs/${id}/say`, { text: "The second" }); const r = await done(id); assert.match(r.answer, /The person answers: The second/); assert.match(r.answer, /Table numbers/, "the other result was kept");
    const raw = llm.seen.at(-1)!.raw; if (provider === "openai") { assert.equal(raw.store, false); assert.equal(raw.input[1].type, "reasoning"); } else assert.equal(raw.messages.find((m: any) => m.tool_calls).tool_calls[0].extra_content.signature, "g");
    brain = (s) => ({ say: `Turn ${s.turns}` }); await ali.browser.post(`crew/runs/${id}/say`, { text: "And now?" }); assert.match((await done(id)).answer, /Turn/);
  }
});

test("it stops when told, at its limit, on a refusal, and tries again when the model is busy", async () => {
  const a = await put(ali, "crew/agents", { name: "Solo", job: "Works", key, model: "m", tools: READ, budget: 5000, steps: 50 }), go = async () => (await ali.browser.post("crew/runs", { agent: a.id, task: "Go" })).id as number;
  brain = () => ({ calls: [["project_brief", {}]] }); let r = await done(await go(), "failed"); assert.match(r.error, /limit of 5000 tokens/); assert.ok(r.spent >= 5000 && r.spent < 7000);
  brain = () => ({ say: "x", wait: 20_000 }); const slow = await go(); await sara.browser.post(`crew/runs/${slow}/stop`, {}); r = await done(slow, "stopped"); assert.match(r.error, /Stopped/);
  brain = () => ({ refuse: "Not this." }); r = await done(await go(), "failed"); assert.match(r.error, /declined.*Not this/);
  brain = () => ({ cut: true, calls: [["write_note", { title: "Half", body: "x" }]] }); r = await done(await go(), "failed"); assert.match(r.error, /cut off/);
  let n = 0; brain = () => (n++ ? { say: "Fine" } : { status: 529 }); assert.equal((await done(await go())).answer, "Fine");
  brain = () => ({ status: 400 }); r = await done(await go(), "failed"); assert.match(r.error, /error 400/); assert.ok(!r.error.includes("good-key"));
  await assert.rejects(ali.browser.post("crew/runs", { agent: a.id, task: "" }), /what the agent should do/);
});

test("other agents see them, and start only those an admin opened", async () => {
  const token = await sara.browser.post("tokens", { name: "Claude", scopes: ["requests", "notes", "code:read"] }), tool = async (name: string, args = {}) => { const r = await (await fetch(`${w.url}/mcp/${w.org}/shop`, { method: "POST", headers: { authorization: `Bearer ${token.token}`, "content-type": "application/json", accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json() as any; return r.result.isError ? `ERROR ${r.result.content[0].text}` : JSON.parse(r.result.content[0].text); };
  brain = () => ({ say: "Hello from inside" }); assert.match(await tool("run_agent", { agent: "Scout", task: "Hi" }), /Only people may start/);
  await put(ali, "crew/agents", { name: "Open", job: "Helps anyone", key, model: "m", tools: READ, open: true }); assert.ok((await tool("list_agents")).agents.some((a: any) => a.name === "Open" && a.you_may_start_it));
  const { run } = await tool("run_agent", { agent: "open", task: "Hi" }), r = await tool("agent_run", { run, wait_seconds: 20 }); assert.equal(r.state, "done"); assert.equal(r.answer, "Hello from inside");
  assert.equal((await tool("list_requests")).requests.length, 0); assert.match(await tool("agent_status"), /no server agent/); assert.match(await tool("withdraw_request", { id: 99 }), /no request 99/);
  const asked = await sara.browser.post("requests", { title: "Dark mode", need: "Please" }); assert.equal((await tool("list_requests", { which: "from_me" })).requests[0].title, "Dark mode"); assert.equal((await tool("withdraw_request", { id: asked.id })).withdrawn, asked.id); assert.equal((await tool("list_requests")).requests.length, 0);
  await ali.browser.raw("DELETE", `crew/keys/${key}`); await assert.rejects(ali.browser.post("crew/runs", { agent: "Scout", task: "Hi" }), /no key any more/);
});
