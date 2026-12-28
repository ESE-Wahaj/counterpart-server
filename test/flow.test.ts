import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { until, write } from "./helpers.ts";
import { CALL, state, team } from "./team.ts";

test("ask through Claude's tools, approve, build, check on both computers, arrive by itself", async (c) => {
  const t = await team(c);
  const client = new Client({ name: "test", version: "1" });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: ["--disable-warning=ExperimentalWarning", fileURLToPath(new URL("../src/cli.ts", import.meta.url)), "mcp", t.app.root] }));
  const call = async (name: string, args = {}) => ((await client.callTool({ name, arguments: args })).content as { text: string }[])[0]!.text;
  assert.match(await call("find_in_project", { query: "login" }), /Nothing/);
  assert.match(await call("ask_teammate", { title: "Login", need: "Log in from the app", example_calls: CALL }), /Request #1 sent to Ali/);
  assert.equal((await t.app.api.get("requests/1")).state, "pending");
  await t.web.browser.post("requests/1/approve");
  const done = await state(t, 1, "accepted", "failed", "rejected");
  assert.equal(done.state, "accepted", JSON.stringify(done.events));
  assert.match(done.events.at(-1).text, /Shared with everyone as version 2[\s\S]*✓ logs in/);
  await until("code to arrive", () => readFileSync(join(t.app.root, "server.js"), "utf8").includes("/login"));
  // Now that it exists, asking again shows the real thing instead of bothering Ali.
  assert.match(await call("ask_teammate", { title: "Login", need: "Log in" }), /not_sent_yet[\s\S]*\/login/);
  assert.match(await call("start_work", { what: "Change the server", files: ["server.js"] }), /Nobody else/);
  assert.match(await call("write_note", { title: "Login rules", body: "Use [[server.js]].", kind: "decision" }), /Saved/);
  assert.match(await call("write_note", { title: "Login rules", body: "Tokens last a day.", mode: "add" }), /Saved/);
  assert.ok(!(await call("project_brief")).includes("Login rules"), "an agent's decision waits for a person"); const rule = (await t.app.browser.get("notes")).find((n: any) => n.title === "Login rules"); await t.app.browser.post(`notes/${rule.number}/accept`, { edition: rule.edition });
  assert.match(await call("read_note", { title: "login rules" }), /server\.js[\s\S]*Tokens last a day/);
  const brief = await call("project_brief");
  assert.match(brief, /Login rules/);
  assert.ok(brief.includes('"Ali"') && !brief.includes(t.app.local.token));
  await client.close();
});
test("a wrong first try is fixed using what the checks found", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "FAIL_ONCE", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  const done = await state(t, r.id, "accepted", "failed");
  assert.equal(done.state, "accepted");
  assert.ok(done.events.some((e: any) => /Checks failed[\s\S]*token/.test(e.text)));
});
test("work that never passes, gives up, or edits protected files is not delivered", async (c) => {
  const t = await team(c);
  for (const [need, why] of [["ALWAYS_WRONG", /response\.token/], ["GIVE_UP", /cannot be done/], ["TOUCH_CONFIG", /counterpart\.json/]] as const) {
    const r = await t.app.api.post("requests", { title: need, need, contract: CALL });
    await t.web.browser.post(`requests/${r.id}/approve`);
    const done = await state(t, r.id, "accepted", "failed", "delivered");
    assert.equal(done.state, "failed", need);
    assert.match(done.events.at(-1).text, why);
  }
  assert.equal(await t.head(), 1);
});
test("the requester can use their own AI when the teammate is away", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "login", contract: CALL });
  await t.app.browser.post(`requests/${r.id}/takeover`);
  assert.equal((await state(t, r.id, "accepted", "failed")).assignee, t.app.id);
});
test("changed commands wait for the person to accept them", async (c) => {
  const t = await team(c);
  write(t.web.root, { "counterpart.json": JSON.stringify({ checks: ["node --version"] }) });
  await until("the warning", () => t.logs.some((l) => /new or changed/.test(l)));
  assert.equal(await t.head(), 1);
});

