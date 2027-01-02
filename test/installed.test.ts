import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { world } from "./helpers.ts";

// People get one packed file, not this folder. What works here can still be broken there.
test("the program people download gives an agent its tools", async (c) => {
  const w = await world(), ali = await w.person("Ali", "web"), dir = join(w.dir, "installed");
  mkdirSync(dir); copyFileSync(fileURLToPath(new URL("../app/dist/counterpart.tgz", import.meta.url)), join(dir, "p.tgz"));
  assert.equal(spawnSync("tar", ["-xzf", "p.tgz"], { cwd: dir, windowsHide: true }).status, 0);
  const said = spawnSync(process.execPath, [join(dir, "package/cli.js"), "--version"], { cwd: dir, encoding: "utf8", windowsHide: true }); assert.equal(said.stdout.trim(), JSON.parse(readFileSync(fileURLToPath(new URL("../package.json", import.meta.url)), "utf8")).version, said.stderr);
  const cli = join(dir, "package", "cli.js"), help = spawnSync("node", [cli, "help"], { encoding: "utf8", windowsHide: true });
  assert.match(help.stdout, /counterpart setup/);
  const agent = new Client({ name: "test", version: "1" }); c.after(() => agent.close());
  await agent.connect(new StdioClientTransport({ command: "node", args: [cli, "mcp", ali.root] }));
  assert.ok((await agent.listTools()).tools.some((t) => t.name === "ask_teammate"));
  const r = await agent.callTool({ name: "project_brief", arguments: {} }) as { content: { text: string }[] };
  assert.match(r.content[0]!.text, /Ali/);
});
