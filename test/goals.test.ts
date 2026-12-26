import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { learnedFrom } from "../src/client/builder.ts";
import { readPlan } from "../src/client/planner.ts";
import { stepsOf } from "../src/client/steps.ts";
import { runProject } from "../src/runner.ts";
import { fakeGitHub } from "./fake-github.ts";
import { pass, until, world, write } from "./helpers.ts";
import { CONFIG, SERVER } from "./team.ts";

let w: Awaited<ReturnType<typeof world>>, gh: Awaited<ReturnType<typeof fakeGitHub>>, ali: any, sara: any, robot: Awaited<ReturnType<typeof runProject>>;
const logs: string[] = [];
before(async () => {
  gh = await fakeGitHub(); w = await world({ GITHUB_API_URL: gh.url, SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  write(ali.root, { "server.js": SERVER, "counterpart.json": CONFIG }); await ali.ws.publish("Start", pass);
  process.env.COUNTERPART_AGENT_COMMAND = `node "${fileURLToPath(new URL("./fake-ai.mjs", import.meta.url))}"`;
  await ali.browser.raw("PUT", "agent", { parallel: 2, minutes: 1 });
  robot = await runProject(w.url, (await ali.browser.post("agent/key")).token, (s) => logs.push(s), 50);
  await ali.browser.post("agent/allow", { commands: (await ali.browser.get("agent")).commands });
});
after(async () => { await robot?.stop(); gh.end(); await w.end(); });
const goal = (need: string, who = ali.browser) => who.post("goals", { title: "Take payments", need });
const reach = (id: number, ...want: string[]) => until(`goal ${id} to be ${want}`, async () => { const g = await ali.browser.get(`goals/${id}`); return want.includes(g.state) && g; }).catch(async (e) => { throw new Error(`${e.message}\n${logs.join("\n")}\n${JSON.stringify(await ali.browser.get(`goals/${id}`), null, 1)}`); });

test("a goal is planned, approved by a person, and built part by part, side by side where possible", async () => {
  const g = await goal("Let people pay"); assert.equal(g.state, "planning");
  const r = await reach(g.id, "ready", "failed"); assert.equal(r.state, "ready", r.detail);
  assert.equal(r.plan.parts.length, 3); assert.equal(r.parts.length, 0, "nothing is built before a person says yes");
  const seen = await until("the steps", async () => { const l = await ali.browser.get(`live/goal/${g.id}`); return l.steps.length && l; });
  assert.equal(seen.steps[0].text, "Reads server.js"); assert.ok(!JSON.stringify(seen).includes("sk_live_"), "keys never show up in what people watch");
  await assert.rejects(ali.api.post(`goals/${g.id}/start`), /Only a person/);
  await assert.rejects(ali.browser.post(`goals/${g.id}/start`, { plan: { parts: [{ title: "a", need: "b", after: [1] }] } }), /cannot wait/);
  // The person's own wording is what gets built.
  r.plan.parts[2].title = "Join them"; await ali.browser.post(`goals/${g.id}/start`, { plan: r.plan });
  let most = 0, early = false;
  const done = await until("the goal", async () => { const x = await ali.browser.get(`goals/${g.id}`), s = x.parts.map((p: any) => p.state); most = Math.max(most, s.filter((v: string) => v === "building").length); if (s[2] !== "waiting" && !(s[0] === "accepted" && s[1] === "accepted")) early = true; return ["done", "cancelled"].includes(x.state) && x; }).catch((e) => { throw new Error(`${e.message}\n${logs.join("\n")}`); });
  assert.equal(done.state, "done"); assert.equal(most, 2, "two parts were built at the same moment"); assert.ok(!early, "the third waited for both");
  assert.equal(done.parts[2].title, "Join them"); assert.ok(Math.abs(done.spent - 0.55) < 0.001, `cost ${done.spent}`);
  const files = (await ali.browser.get("graph")).nodes.map((n: any) => n.label); for (const f of ["one.txt", "two.txt", "three.txt"]) assert.ok(files.includes(f), f);
  assert.ok((await ali.browser.get("insights")).spent > 0.5);
  const paid = (await ali.browser.get("insights")).costs; assert.equal(paid.length, 1, "one agent, one month"); assert.ok(paid[0].robot && paid[0].built === 3 && paid[0].planned === 1 && Math.abs(paid[0].cost - 0.55) < 0.001, JSON.stringify(paid));
});
test("what an agent learned becomes a note, and a note whose file changed later says so", async () => {
  const find = async (t: string) => (await ali.browser.get("notes")).find((n: any) => n.title === t);
  const n = await find("Files end with a new line"); assert.equal(n.kind, "note", "agents never make decisions for the team"); assert.equal(n.author, "Server agent"); assert.equal(n.changed, null);
  assert.match((await ali.browser.get(`notes/${n.number}`)).body, /The reader skips[\s\S]*\[\[#2\]\][\s\S]*\[\[server\.js\]\]/);
  await ali.ws.pull(); await sara.ws.pull(); write(sara.root, { "server.js": `${SERVER}// more\n` }); await sara.ws.publish("Touch the server", pass);
  assert.deepEqual((await find("Files end with a new line")).changed, ["server.js"]);
  const c = await ali.api.get(`context?task=${encodeURIComponent("change how the reader handles files with a new line")}&files=server.js`); assert.deepEqual(c.knowledge[0].files_changed_since, ["server.js"]);
  await assert.rejects(ali.api.post(`notes/${n.number}/right`), /Only a person/); await sara.browser.post(`notes/${n.number}/right`); assert.equal((await find("Files end with a new line")).changed, null);
});
test("an AI may set a goal, but a person allows the planning, answers its questions, and can stop it", async () => {
  const g = await goal("ASK_ME about paying", ali.api); assert.equal(g.state, "asked");
  await new Promise((r) => setTimeout(r, 400)); assert.equal((await ali.browser.get(`goals/${g.id}`)).state, "asked");
  await sara.browser.post(`goals/${g.id}/plan`); const q = await reach(g.id, "ready"); assert.deepEqual(q.plan.questions, ["Card or cash?"]);
  await ali.browser.post(`goals/${g.id}/plan`, { say: "Card" }); const again = await until("the new plan", async () => { const x = await ali.browser.get(`goals/${g.id}`); return x.state === "ready" && !x.plan.questions.length && x; });
  assert.match(again.need, /Ali adds: Card/); await ali.browser.post(`goals/${g.id}/start`, {});
  await assert.rejects(sara.browser.post(`goals/${g.id}/cancel`), /Only the person/); await ali.browser.post(`goals/${g.id}/cancel`);
  const x = await ali.browser.get(`goals/${g.id}`); assert.equal(x.state, "cancelled"); assert.ok(x.parts.every((p: any) => p.state === "cancelled"));
  const bad = await goal("BAD_PLAN"); assert.match((await reach(bad.id, "failed")).detail, /cannot wait for part 5/);
});
test("a part that fails holds back only what needs it, and a person decides", async () => {
  const g = await goal("BREAKS in the middle"); await reach(g.id, "ready"); await ali.browser.post(`goals/${g.id}/start`, {});
  const x = await until("the failure", async () => { const x = await ali.browser.get(`goals/${g.id}`), s = x.parts.map((p: any) => p.state); return s[1] === "failed" && !["building", "approved"].includes(s[0]) && x; });
  assert.equal(x.state, "running"); assert.equal(x.parts[2].state, "waiting");
  await ali.browser.post(`requests/${x.parts[2].id}/approve`); await until("the third part anyway", async () => { const s = (await ali.browser.get(`requests/${x.parts[2].id}`)).state; return ["accepted", "failed"].includes(s); });
  await ali.browser.post(`requests/${x.parts[1].id}/cancel`); if ((await ali.browser.get(`requests/${x.parts[0].id}`)).state === "failed") await ali.browser.post(`requests/${x.parts[0].id}/cancel`);
  const y = await ali.browser.get(`goals/${g.id}`); assert.notEqual(y.state, "running", JSON.stringify(y.parts.map((p: any) => p.state)) + logs.slice(-8).join("\n"));
});
test("reads what each agent prints while it works", () => {
  const at = (o: unknown) => stepsOf(JSON.stringify(o), "C:\\work\\p").steps.map((s) => `${s.kind}: ${s.text}`);
  assert.deepEqual(at({ type: "assistant", message: { content: [{ type: "tool_use", name: "Edit", input: { file_path: "C:\\work\\p\\src\\a.js" } }] } }), ["edit: Changes src/a.js"]);
  assert.deepEqual(at({ type: "item.completed", item: { type: "file_change", changes: [{ path: "c:/work/p/b.js" }] } }), ["edit: Changes b.js"]);
  assert.deepEqual(at({ type: "tool_use", part: { tool: "read", state: { input: { filePath: "C:\\work\\p\\c.js" } } } }), ["read: Reads c.js"]);
  for (const c of ['"C:\\WINDOWS\\System32\\WindowsPowerShell\\v1.0\\powershell.exe" -Command \'npm test\'', "/bin/bash -lc 'npm test'", "npm test"]) assert.deepEqual(at({ type: "item.completed", item: { type: "command_execution", command: c } }), ["run: Runs npm test"]);
  assert.deepEqual(stepsOf("not json", "/x").steps, []); assert.equal(stepsOf('{"type":"result","total_cost_usd":0.2}', "/x").cost, 0.2);
  assert.deepEqual(learnedFrom("Done.\n\n- **REMEMBER:** A | Because. | a.js").learned, [{ title: "A", body: "Because.", files: ["a.js"] }]); assert.equal(learnedFrom("Done.\nREMEMBER: A | B | c").summary, "Done.");
  assert.equal(readPlan('text ```json\n{"parts":[]}\n```').parts.length, 0); assert.throws(() => readPlan("no plan"), /no plan/);
});
