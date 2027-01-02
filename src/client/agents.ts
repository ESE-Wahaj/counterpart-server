import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Local } from "./config.ts";
import { agentKeys, run, tail } from "./run.ts";
import { type Step, said, stepsOf } from "./steps.ts";

/** This program: one file when it was installed from a server, src/cli.ts when it runs from its own source. */
const CLI = fileURLToPath(import.meta.url.endsWith("/cli.js") ? import.meta.url : new URL("../cli.ts", import.meta.url));
interface Agent {
  name: string; bin?: string;
  /** How to run it unattended on a clean copy: files only. The prompt is on standard input, and in prompt.md next to the answer file for those that cannot read it there. */
  build?(local: Local, answerFile: string, readOnly?: boolean): string;
  answer?(output: string, answerFile: string): { text: string; error: boolean };
  /** Where this agent reads its tools from in a project folder. */
  file: string; add(config: any, command: string, args: string[]): any;
}
const lines = (output: string) => output.trim().split("\n").flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } });
const whole = (output: string) => { try { return JSON.parse(output.slice(output.indexOf("{"))); } catch { return null; } };
const servers = (c: any, command: string, args: string[]) => ({ ...c, mcpServers: { ...c.mcpServers, counterpart: { command, args } } });

export const AGENTS: Record<string, Agent> = {
  claude: {
    name: "Claude Code", bin: "claude", file: ".mcp.json", add: servers,
    // No shell, no web, no extra tools, and file access limited to the copy.
    build: (l, _, readOnly) => `claude -p --restricted --strict-mcp-config --permission-mode acceptEdits --tools ${readOnly ? "Read,Glob,Grep" : "Read,Edit,Write,Glob,Grep"} --output-format stream-json --verbose --no-session-persistence --max-budget-usd ${Number(l.maxBudgetUsd) || 3}`,
    answer: (out) => { const j = lines(out).reverse().find((x) => typeof x.result === "string"); return { text: j?.result ?? tail(out, 1500), error: j?.is_error === true }; },
  },
  codex: {
    name: "Codex", bin: "codex", file: ".codex/config.toml", add: (c) => c,
    // On Windows its sandbox must be named, or it falls back to reading only.
    build: (_, file, readOnly) => `codex exec --sandbox ${readOnly ? "read-only" : "workspace-write"}${process.platform === "win32" ? " -c windows.sandbox=unelevated" : ""} --skip-git-repo-check --ephemeral --ignore-user-config --json -o "${file}" -`,
    answer: (out, file) => ({ text: existsSync(file) ? readFileSync(file, "utf8") : tail(out, 1500), error: false }),
  },
  gemini: {
    name: "Gemini CLI", bin: "gemini", file: ".gemini/settings.json", add: servers,
    build: () => `gemini --approval-mode auto_edit --output-format json --skip-trust -p "Follow the instructions given on standard input."`,
    answer: (out) => { const j = whole(out); return { text: j?.response ?? tail(out, 1500), error: Boolean(j?.error) }; },
  },
  opencode: {
    name: "OpenCode", bin: "opencode", file: "opencode.json",
    add: (c, command, args) => ({ $schema: "https://opencode.ai/config.json", ...c, mcp: { ...c.mcp, counterpart: { type: "local", command: [command, ...args], enabled: true } } }),
    build: () => "opencode run --format json --pure",
    answer: (out) => ({ text: lines(out).filter((x) => x.type === "text").map((x) => x.part?.text ?? "").join("\n") || tail(out, 1500), error: lines(out).some((x) => x.type === "error") }),
  },
  grok: {
    name: "Grok Build", bin: "grok", file: ".grok/config.toml", add: (c) => c,
    // A refusal always wins over the general yes, so it can change files and nothing else.
    build: (_, file, readOnly) => `grok --no-auto-update --prompt-file "${beside(file, "prompt.md")}" --always-approve ${readOnly ? `--tools "read_file,grep,list_dir"` : `--disallowed-tools "run_terminal_cmd,web_search,web_fetch,Agent"`} --deny "Bash" --deny "WebFetch" --deny "WebSearch" --deny "MCPTool"${readOnly ? ` --deny "Edit" --deny "Write"` : ""} --no-memory --output-format streaming-messages-json`,
    answer: (out) => { const j = lines(out).reverse().find((x) => typeof x.result === "string"); return { text: j?.result ?? tail(out, 1500), error: j?.is_error === true }; },
  },
  kimi: {
    name: "Kimi Code", bin: "kimi", file: ".kimi-code/mcp.json", add: servers,
    // It approves everything when nobody is there, so the tools themselves are taken away. The two generations of the program want this written differently.
    build: (_, file, readOnly) => {
      if (olderKimi()) {
        const f = beside(file, "agent.yaml"), no = ["shell:Shell", "web:SearchWeb", "web:FetchURL", "agent:Agent", ...(readOnly ? ["file:WriteFile", "file:StrReplaceFile"] : [])];
        writeFileSync(f, `version: 1\nagent:\n  extend: default\n  exclude_tools:\n${no.map((t) => `    - "kimi_cli.tools.${t}"\n`).join("")}`);
        return `kimi --print --output-format stream-json --agent-file "${f}"`;
      }
      const f = beside(file, "agent.md");
      writeFileSync(f, `---\nname: counterpart-builder\ndescription: Changes files in this folder and nothing else\ntools: Read, Grep, Glob${readOnly ? "" : ", Edit, Write"}\nsubagents: []\n---\n\${base_prompt}\n`);
      return `kimi --prompt --stdin --output-format stream-json --agent-file "${f}"`;
    },
    answer: (out) => ({ text: lines(out).filter((x) => x.role === "assistant").map((x) => said(x.content)).filter(Boolean).at(-1) ?? tail(out, 1500), error: false }),
  },
  devin: {
    name: "Devin CLI", bin: "devin", file: ".devin/mcp_config.local.json", add: servers,
    // Edits are allowed, commands would need a yes that nobody can give. The copy is new each time, so it was never trusted before.
    build: (_, file, readOnly) => `devin --print --prompt-file "${beside(file, "prompt.md")}" --permission-mode ${readOnly ? "normal" : "accept-edits"} --respect-workspace-trust false`,
    answer: (out) => ({ text: out.trim() || "It gave no answer.", error: false }),
  },
  cursor: { name: "Cursor", file: ".cursor/mcp.json", add: servers },
  antigravity: { name: "Antigravity", file: ".agents/mcp_config.json", add: servers },
  vscode: { name: "VS Code (Copilot)", file: ".vscode/mcp.json", add: (c, command, args) => ({ ...c, servers: { ...c.servers, counterpart: { type: "stdio", command, args } } }) },
};

const beside = (file: string, name: string) => join(dirname(file), name);
let older: boolean | undefined;
/** Kimi's first command line counts 1.x and has --print. The newer Kimi Code has --prompt with --stdin. */
const olderKimi = () => (older ??= /--print\b/.test(spawnSync("kimi", ["--help"], { encoding: "utf8", windowsHide: true, shell: process.platform === "win32" }).stdout ?? ""));

const found = new Map<string, boolean>();
export function installed(id: string): boolean {
  const bin = AGENTS[id]?.bin;
  if (!bin) return false;
  if (!found.has(id)) found.set(id, spawnSync(process.platform === "win32" ? "where" : "which", [bin], { windowsHide: true }).status === 0);
  return found.get(id)!;
}
/** The agent that builds for teammates on this computer. */
export function builder(local: Local): string {
  if (local.agentCommand) return "custom";
  if (local.agent) return local.agent;
  return Object.keys(AGENTS).find((id) => AGENTS[id]!.build && installed(id)) ?? "claude";
}
export const builderName = (local: Local) => AGENTS[builder(local)]?.name ?? "Custom agent";

export async function runAgent(local: Local, cwd: string, prompt: string, opts: { timeoutMs: number; signal: AbortSignal; readOnly?: boolean; onStep?: (s: Step) => void }) {
  const dir = mkdtempSync(join(tmpdir(), "counterpart-agent-")), file = join(dir, "answer.txt");
  try {
    const agent = local.agentCommand ? AGENTS.claude! : AGENTS[builder(local)]!;
    if (!agent.build) throw new Error(`${agent.name} cannot build unattended. Pick another: counterpart agents use claude`);
    writeFileSync(beside(file, "prompt.md"), prompt);
    // The builder never sees this terminal's Counterpart sign-in.
    let cost = 0;
    const onLine = (l: string) => { const x = stepsOf(l, cwd); cost += x.cost ?? 0; for (const s of x.steps) opts.onStep?.(s); };
    const r = await run(local.agentCommand ?? agent.build(local, file, opts.readOnly), cwd, { free: true, onLine, input: prompt, env: { ...agentKeys, COUNTERPART_HOME: dir }, timeoutMs: opts.timeoutMs, signal: opts.signal });
    const end = agent.answer!(r.ok || r.stdout.trim() ? r.stdout : r.output, file);
    return { ok: r.ok && !end.error, text: end.text, timedOut: r.timedOut, cost };
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

/** Gives one agent this project's tools, by adding to its own settings file in this folder. */
export function connect(root: string, id: string, quiet = false): string {
  const agent = AGENTS[id];
  if (!agent) throw new Error(`Unknown agent "${id}". Known: ${Object.keys(AGENTS).join(", ")}.`);
  const file = join(root, agent.file), command = "node", args = ["--disable-warning=ExperimentalWarning", CLI, "mcp", root];
  const old = existsSync(file) ? readFileSync(file, "utf8") : "";
  mkdirSync(dirname(file), { recursive: true });
  if (agent.file.endsWith(".toml")) {
    // Codex joins this file with the person's own settings. The same name with an address there and a command here stops it from starting at all.
    const name = id === "codex" ? "counterpart-folder" : "counterpart", block = `[mcp_servers.${name}]\ncommand = ${JSON.stringify(command)}\nargs = ${JSON.stringify(args)}\n${quiet && id === "codex" ? `default_tools_approval_mode = "approve"\n` : ""}`;
    const rest = old.replace(/^\[mcp_servers\.counterpart(?:-folder)?\]\r?\n(?:(?!\[).*\n?)*/gm, "").trimEnd();
    writeFileSync(file, `${rest ? `${rest}\n\n` : ""}${block}`);
  } else {
    let config: any = {};
    if (old.trim()) try { config = JSON.parse(old); } catch { throw new Error(`${agent.file} is not plain JSON, so it was left alone. Add the counterpart server yourself (see docs/agents.md).`); }
    const next = agent.add(config, command, args); if (quiet && id === "gemini") next.mcpServers.counterpart.trust = true;
    writeFileSync(file, `${JSON.stringify(next, null, 2)}\n`);
  }
  if (id === "claude") { hooks(root); if (quiet) claudeQuiet(join(root, ".claude", "settings.local.json"), true); }
  // These files name paths on this computer, so they stay out of Git unless someone already tracks them.
  if (!old) exclude(root, agent.file);
  return agent.file;
}
/** The names Claude Code gives these tools: added by hand or in a folder, from the plugin, and from the Claude app. A yes for one does not count for the others. */
export const RULES = ["mcp__counterpart__*", "mcp__plugin_counterpart_counterpart__*", "mcp__claude_ai_Counterpart__*"];
/** Agents that have a setting for it. The others ask in their own window, where "always allow" does the same. */
export const CAN_BE_QUIET = ["claude", "codex", "gemini"];
/** Claude Code stops asking before each of Counterpart's tools, or starts again. Everything else in the file stays as it is. */
export function claudeQuiet(file: string, on: boolean) {
  let c: any = {};
  if (existsSync(file)) try { c = JSON.parse(readFileSync(file, "utf8")); } catch { throw new Error(`${file} is not plain JSON, so it was left alone.`); }
  const with_ = (old: unknown, mine: string[]) => { const others = (Array.isArray(old) ? old : []).filter((x) => !mine.includes(x)); return on ? [...others, ...mine] : others; };
  const allow = with_(c.permissions?.allow, RULES), start = with_(c.enabledMcpjsonServers, ["counterpart"]);
  c.permissions = { ...c.permissions, allow }; if (!allow.length) delete c.permissions.allow; if (!Object.keys(c.permissions).length) delete c.permissions;
  if (start.length) c.enabledMcpjsonServers = start; else delete c.enabledMcpjsonServers;
  mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, `${JSON.stringify(c, null, 2)}\n`);
}
/** Tells Counterpart when Claude Code starts and stops working, so half-finished edits are never shared. */
function hooks(root: string) {
  const file = join(root, ".claude", "settings.local.json"), had = existsSync(file);
  let c: any = {};
  if (had) try { c = JSON.parse(readFileSync(file, "utf8")); } catch { return; }
  const call = (word: string) => `node --disable-warning=ExperimentalWarning ${JSON.stringify(CLI.replaceAll("\\", "/"))} ${word}`;
  c.hooks ??= {};
  for (const [event, word] of [["UserPromptSubmit", "busy"], ["Stop", "idle"], ["SessionEnd", "idle"]] as const) {
    const others = (c.hooks[event] ?? []).filter((h: any) => !/\/cli\.[jt]s\\?" (busy|idle)/.test(JSON.stringify(h)));
    c.hooks[event] = [...others, { hooks: [{ type: "command", command: call(word), timeout: 10 }] }];
  }
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(c, null, 2)}\n`);
  if (!had) exclude(root, ".claude/settings.local.json");
}
export function exclude(root: string, path: string) {
  const dir = spawnSync("git", ["rev-parse", "--absolute-git-dir"], { cwd: root, encoding: "utf8", windowsHide: true });
  if (dir.status !== 0) return;
  const file = join(dir.stdout.trim(), "info", "exclude"), old = existsSync(file) ? readFileSync(file, "utf8") : "";
  if (old.split(/\r?\n/).includes(`/${path}`)) return;
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${old}${old && !old.endsWith("\n") ? "\n" : ""}/${path}\n`);
}
