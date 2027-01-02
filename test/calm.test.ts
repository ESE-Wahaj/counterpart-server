import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, test } from "node:test";
import { claudeQuiet, connect, RULES } from "../src/client/agents.ts";

const dir = mkdtempSync(join(tmpdir(), "counterpart-calm-")), read = (f: string) => readFileSync(join(dir, f), "utf8"), json = (f: string) => JSON.parse(read(f));
after(() => rmSync(dir, { recursive: true, force: true }));

test("one yes covers all tools under every name, and taking it back leaves the rest alone", () => {
  const f = join(dir, "s", "settings.json"); mkdirSync(join(dir, "s")); const mine = { model: "x", permissions: { allow: ["Bash(ls:*)"], deny: ["Read(.env)"] } }; writeFileSync(f, JSON.stringify(mine));
  claudeQuiet(f, true); claudeQuiet(f, true); assert.deepEqual(json("s/settings.json"), { model: "x", permissions: { allow: ["Bash(ls:*)", ...RULES], deny: ["Read(.env)"] }, enabledMcpjsonServers: ["counterpart"] });
  for (const r of RULES) assert.match(r, /^mcp__[A-Za-z_]*[Cc]ounterpart__\*$/, "never more than Counterpart's own tools");
  claudeQuiet(f, false); assert.deepEqual(json("s/settings.json"), mine);
  const none = join(dir, "s", "none.json"); claudeQuiet(none, true); claudeQuiet(none, false); assert.deepEqual(json("s/none.json"), {});
  writeFileSync(none, "{ // a comment\n}"); assert.throws(() => claudeQuiet(none, true), /left alone/); assert.match(read("s/none.json"), /a comment/);
});
test("nobody is made quiet without asking, and connecting again keeps the choice", () => {
  connect(dir, "claude"); connect(dir, "codex"); connect(dir, "gemini");
  assert.equal(json(".claude/settings.local.json").permissions, undefined); assert.doesNotMatch(read(".codex/config.toml"), /approve/); assert.equal(json(".gemini/settings.json").mcpServers.counterpart.trust, undefined);
  for (const id of ["claude", "codex", "gemini"]) { connect(dir, id, true); connect(dir, id, true); }
  assert.deepEqual(json(".claude/settings.local.json").permissions.allow, RULES); assert.equal(read(".codex/config.toml").match(/default_tools_approval_mode = "approve"/g)?.length, 1); assert.equal(json(".gemini/settings.json").mcpServers.counterpart.trust, true); assert.ok(json(".claude/settings.local.json").hooks.Stop);
  connect(dir, "codex"); connect(dir, "gemini"); assert.doesNotMatch(read(".codex/config.toml"), /approve/); assert.equal(json(".gemini/settings.json").mcpServers.counterpart.trust, undefined);
});
test("an agent cannot give itself the yes", () => {
  const home = join(dir, "home"), clean = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(CLAUDE|CODEX|GEMINI|AI_AGENT)/.test(k))), run = (env: object, ...a: string[]) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", resolve("src/cli.ts"), "allow", "--everywhere", ...a], { encoding: "utf8", cwd: dir, env: { ...clean, CLAUDE_CONFIG_DIR: home, ...env } });
  for (const env of [{ CLAUDECODE: "1" }, { AI_AGENT: "x" }, { CODEX_THREAD_ID: "x" }, { GEMINI_CLI: "1" }]) { const r = run(env); assert.notEqual(r.status, 0); assert.match(r.stderr, /Only a person/); } assert.ok(!existsSync(join(home, "settings.json")));
  assert.equal(run({}).status, 0); assert.deepEqual(json("home/settings.json").permissions.allow, RULES); assert.equal(run({}, "--off").status, 0); assert.deepEqual(json("home/settings.json"), {});
});
